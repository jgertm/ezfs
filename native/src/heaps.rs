//! The memory heaps of each GPU as its Vulkan driver gives them, with
//! the budget the driver gives this process in each and what the
//! process holds of it (`VK_EXT_memory_budget`).
//!
//! Firefox's WebGPU (wgpu) refuses a new resource, and takes a device
//! as lost, when what its process holds in any heap is 95 % of the
//! heap's budget or more (wgpu-hal 30, src/vulkan/device.rs,
//! `error_if_would_oom_on_resource_allocation` and `check_if_oom`). A
//! budget is what the driver says is left for the process, and other
//! processes on the GPU change it. `--vulkan-memory` prints the budgets
//! as they change, for a worker on which Firefox says "Not enough
//! memory left" (browser/README.md).

use std::time::{Duration, Instant};

use ash::vk;

const MIB: u64 = 1 << 20;

/// Prints each heap of each GPU, then a line whenever a budget or what
/// the process holds changes by a MiB, for `seconds`.
pub fn watch(seconds: f64) -> Result<(), String> {
    // SAFETY: the system's Vulkan loader, as wgpu loads it.
    let entry = unsafe { ash::Entry::load() }.map_err(|e| format!("no Vulkan loader: {e}"))?;
    let application = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
    // SAFETY: an instance with no layer and no extension.
    let instance = unsafe { entry.create_instance(&vk::InstanceCreateInfo::default().application_info(&application), None) }.map_err(|e| format!("a Vulkan instance: {e}"))?;
    // SAFETY: the instance lives to the end of this function.
    let devices = unsafe { instance.enumerate_physical_devices() }.map_err(|e| format!("the GPUs: {e}"))?;
    let mut watched = Vec::new();
    for device in devices {
        // SAFETY: a device of this instance.
        let properties = unsafe { instance.get_physical_device_properties(device) };
        let name = properties.device_name_as_c_str().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        // SAFETY: as above.
        let extensions = unsafe { instance.enumerate_device_extension_properties(device) }.map_err(|e| format!("{name}: its extensions: {e}"))?;
        if !extensions.iter().any(|e| e.extension_name_as_c_str() == Ok(ash::ext::memory_budget::NAME)) {
            println!("{name}: no VK_EXT_memory_budget: wgpu makes no budget check on it");
            continue;
        }
        watched.push((device, name, Vec::new()));
    }
    let began = Instant::now();
    loop {
        for (device, name, last) in &mut watched {
            let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
            let mut properties = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
            // SAFETY: the device supports the extension whose structure is chained.
            unsafe { instance.get_physical_device_memory_properties2(*device, &mut properties) };
            let memory = properties.memory_properties;
            let heaps: Vec<(u64, u64, u64, bool)> = (0..memory.memory_heap_count as usize)
                .map(|i| (memory.memory_heaps[i].size / MIB, budget.heap_budget[i] / MIB, budget.heap_usage[i] / MIB, memory.memory_heaps[i].flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL)))
                .collect();
            if heaps != *last {
                let said: Vec<String> = heaps
                    .iter()
                    .enumerate()
                    .map(|(i, (size, budget, held, local))| format!("heap {i}{} {size} MiB, budget {budget}, held {held}", if *local { " (the GPU's)" } else { "" }))
                    .collect();
                println!("{:8.3} s {name}: {}", began.elapsed().as_secs_f64(), said.join("; "));
                *last = heaps;
            }
        }
        if began.elapsed().as_secs_f64() >= seconds {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // SAFETY: nothing of the instance is used after this.
    unsafe { instance.destroy_instance(None) };
    Ok(())
}
