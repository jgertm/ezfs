//! The GPU's queue. A native program closes a frame's commands, submits
//! them and presents the picture on a thread of the queue's own: that is
//! about 2 ms on the Steam Deck, in which the program begins the next frame.
//! Every other use of the queue waits until that thread is done, so the GPU
//! gets everything in the order it was asked for. A browser has no such
//! thread, and does all of it at once.

/// The queue. What is given to `then` is done in order; whatever else is asked
/// of the queue, by way of `Deref`, comes after all of that.
pub struct Queue {
    queue: wgpu::Queue,
    #[cfg(not(target_arch = "wasm32"))]
    thread: thread::Thread,
}

impl Queue {
    pub fn new(queue: wgpu::Queue) -> Queue {
        Queue {
            #[cfg(not(target_arch = "wasm32"))]
            thread: thread::Thread::new(queue.clone()),
            queue,
        }
    }

    /// Does `job` after what was given before, without a wait for it here.
    pub fn then(&self, job: impl FnOnce(&wgpu::Queue) + wgpu::WasmNotSend + 'static) {
        #[cfg(not(target_arch = "wasm32"))]
        self.thread.give(Box::new(job));
        #[cfg(target_arch = "wasm32")]
        job(&self.queue);
    }

    /// Waits until all that was given to `then` is done.
    pub fn wait(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.thread.wait();
    }

    /// A new buffer with `contents`, and zeros after them to a multiple of 4
    /// bytes. In a page, `writeBuffer` fills it. Safari 27 sometimes gives an
    /// empty range for a buffer that is mapped at creation, at the start of a
    /// page, and wgpu then ends the page with a RangeError:
    /// <https://github.com/ponkoengine/ponko-website/pull/18>. Thus no code
    /// maps a buffer at creation (`tests::no_buffer_is_mapped_at_creation`).
    /// A native program maps it, which does not wait for the thread.
    pub fn buffer(&self, device: &wgpu::Device, label: &str, contents: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        #[cfg(not(target_arch = "wasm32"))]
        return wgpu::util::DeviceExt::create_buffer_init(device, &wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage });
        #[cfg(target_arch = "wasm32")]
        {
            let whole = contents.len() / 4 * 4;
            let rest = &contents[whole..];
            let size = contents.len().next_multiple_of(4) as u64;
            let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            if whole > 0 {
                self.queue.write_buffer(&buffer, 0, &contents[..whole]);
            }
            if !rest.is_empty() {
                let mut last = [0; 4];
                last[..rest.len()].copy_from_slice(rest);
                self.queue.write_buffer(&buffer, whole as u64, &last);
            }
            buffer
        }
    }

    /// Frees a buffer on the GPU now, and not when its handle is collected. A
    /// browser frees a dropped buffer only once JavaScript collects its
    /// handle, which it does when it pleases (wgpu's WebGPU backend does not
    /// destroy on drop: `impl Drop for WebBuffer`, wgpu 30), and Dawn keeps
    /// the heaps it has suballocated from until the device goes: a page
    /// that streamed in a gigabyte of terrain held it all. Nothing may use
    /// the buffer after; what was submitted before still may (WebGPU,
    /// `GPUBuffer.destroy`), so this waits for that.
    pub fn destroy(&self, buffer: &wgpu::Buffer) {
        self.wait();
        buffer.destroy();
    }

    /// The same for a texture.
    pub fn destroy_texture(&self, texture: &wgpu::Texture) {
        self.wait();
        texture.destroy();
    }
}

impl std::ops::Deref for Queue {
    type Target = wgpu::Queue;

    fn deref(&self) -> &wgpu::Queue {
        self.wait();
        &self.queue
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod thread {
    use std::any::Any;
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::mpsc::{Receiver, Sender, channel};

    pub type Job = Box<dyn FnOnce(&wgpu::Queue) + Send>;

    /// What a job came to: a panic is raised again where it is waited for.
    type Done = Result<(), Box<dyn Any + Send>>;

    /// The thread ends when this is dropped, after what it was given.
    pub struct Thread {
        jobs: Option<Sender<Job>>,
        done: Receiver<Done>,
        /// How many jobs were given and not yet waited for.
        given: Cell<usize>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Thread {
        pub fn new(queue: wgpu::Queue) -> Thread {
            let (jobs, taken) = channel::<Job>();
            let (say, done) = channel();
            let run = move || {
                for job in taken {
                    let came = catch_unwind(AssertUnwindSafe(|| job(&queue)));
                    if say.send(came).is_err() {
                        break;
                    }
                }
            };
            let thread = std::thread::Builder::new().name("gpu queue".into()).spawn(run).expect("a thread for the queue");
            Thread { jobs: Some(jobs), done, given: Cell::new(0), thread: Some(thread) }
        }

        pub fn give(&self, job: Job) {
            self.given.set(self.given.get() + 1);
            self.jobs.as_ref().expect("open until it is dropped").send(job).expect("the queue's thread runs until this is dropped");
        }

        pub fn wait(&self) {
            for _ in 0..self.given.take() {
                if let Err(panic) = self.done.recv().expect("the queue's thread answers every job") {
                    resume_unwind(panic);
                }
            }
        }
    }

    impl Drop for Thread {
        fn drop(&mut self) {
            drop(self.jobs.take());
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);
        loop {
            if let std::task::Poll::Ready(done) = future.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
                return done;
            }
        }
    }

    /// The queue of a device that draws nothing.
    fn queue() -> Queue {
        let mut wanted = wgpu::InstanceDescriptor::new_without_display_handle();
        wanted.backends = wgpu::Backends::NOOP;
        wanted.backend_options.noop = wgpu::NoopBackendOptions::enabled();
        let adapter = block_on(wgpu::Instance::new(wanted).request_adapter(&Default::default())).unwrap();
        Queue::new(block_on(adapter.request_device(&Default::default())).unwrap().1)
    }

    /// Safari can give an empty range for such a buffer (`Queue::buffer`).
    /// This file has the one exception, for a native program.
    #[test]
    fn no_buffer_is_mapped_at_creation() {
        let sources: Vec<_> = std::fs::read_dir("render/src").unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_file() && !path.ends_with("queue.rs")).collect();
        assert!(sources.iter().any(|path| path.ends_with("gpu.rs")));
        for path in sources {
            let source = std::fs::read_to_string(&path).unwrap();
            for (n, line) in source.lines().enumerate() {
                let maps = ["create_buffer_init", "mapped_at_creation: true", "StagingBelt"].iter().any(|call| line.contains(call));
                assert!(!maps, "{}:{}: use `Queue::buffer`: {line}", path.display(), n + 1);
            }
        }
    }

    /// A job that takes a while and then says its number.
    fn slowly(said: &Arc<Mutex<Vec<u32>>>, n: u32) -> impl FnOnce(&wgpu::Queue) + Send + 'static {
        let said = said.clone();
        move |_| {
            std::thread::sleep(Duration::from_millis(20));
            said.lock().unwrap().push(n);
        }
    }

    /// A picture is presented before the surface is configured at another
    /// size, and what is written to the queue comes after what was submitted.
    #[test]
    fn what_was_given_is_done_in_order_before_the_queue_is_used() {
        let (queue, said) = (queue(), Arc::default());
        (0..3).for_each(|n| queue.then(slowly(&said, n)));
        queue.wait();
        assert_eq!(*said.lock().unwrap(), [0, 1, 2]);
        queue.then(slowly(&said, 3));
        queue.submit([]);
        assert_eq!(*said.lock().unwrap(), [0, 1, 2, 3]);
    }

    /// A program that ends has presented its last picture.
    #[test]
    fn what_was_given_is_done_before_the_queue_goes() {
        let said = Arc::default();
        let queue = queue();
        queue.then(slowly(&said, 0));
        drop(queue);
        assert_eq!(*said.lock().unwrap(), [0]);
    }

    /// A lost device ends the native program, as it does on the frame's own
    /// thread: at the next frame, and not again as the queue goes.
    #[test]
    fn a_panic_on_the_queues_thread_is_raised_where_it_is_waited_for() {
        let queue = queue();
        queue.then(|_| panic!("the GPU device was lost"));
        let came = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| queue.wait())).unwrap_err();
        assert_eq!(came.downcast_ref::<&str>(), Some(&"the GPU device was lost"));
        queue.then(|_| panic!("again"));
        drop(queue);
    }
}
