// Films a clip in the page that draws it: `gallery::film` runs this in a
// page opened with `driven` and `stepped` (app/src/start.rs), and then
// calls `flightsimFilm`.
//
// The page draws a frame when asked (`flightsimFrame`), and the frame
// goes from the canvas straight into the browser's own video encoder
// (WebCodecs' `VideoEncoder`), which encodes as fast as it is fed, on
// threads of its own, while later frames are drawn. What the encoder
// gives is put into a WebM file here (`webm`, below), and the file is
// left in `flightsimClip` for the caller to take in one piece. No frame
// leaves the browser, and nothing outside it encodes.
//
// Nothing waits for a frame of the display, a timer or the clock. Frame
// n is step n of the flight and is stamped n / rate seconds, whatever
// time it was drawn at. Where something has to arrive (terrain, the
// meter's reading), the wait is for the GPU to have drawn what it was
// given (`flightsimBusy`), so that frames drawn meanwhile do not queue
// up there ahead of the very thing waited for; where the GPU has
// nothing to do, it is a message to itself, a task like any other,
// which is not held back as timers are. When the encoder has more
// frames than `QUEUED` waiting, the wait is for it to take one.
//
// The clip is measured from what was encoded, not from what was drawn:
// each chunk is decoded again (`VideoDecoder`) and its luma compared
// with the frames before, which also shows that the file decodes and
// that every frame in it was drawn anew. See `gallery::Temporal`.
//
// The frames asked for as pictures (`stills`) are taken from the very
// frames given to the encoder, before it has them: each is drawn into a
// canvas of its own and made a PNG there, while filming goes on, and
// left in `flightsimStills` beside the clip. They are the canvas's RGB,
// not the clip's Y'CbCr.
//
// And the time the GPU took to draw each frame of the clip is gathered
// as it arrives (`flightsimGpuTimes`): from WebGPU's timestamp queries,
// the start of the frame's first pass to the end of its last, as
// `/bench` measures it. That is the renderer's own work, and leaves out
// taking the frame from the canvas, encoding it, and everything else
// the page and the browser do. The frames drawn while the terrain came
// in and the exposure settled, before the first frame of the clip, are
// the warm-up: they are not timed. See `gallery::Speed`.
(() => {
    const QUEUED = 4;
    const turn = () => new Promise(done => {
        const channel = new MessageChannel();
        channel.port1.onmessage = () => done();
        channel.port2.postMessage(0);
    });
    const drawn = async () => { do { await turn(); } while (window.flightsimBusy()); };

    // A WebM file: Matroska, as https://www.matroska.org/technical/elements.html
    // lists its elements and https://www.webmproject.org/docs/container/
    // says which of them WebM has. Every element is an id, the size of
    // its content as a variable-length integer, and the content.
    const size = n => {
        // Eight bytes always: sizes are then known before contents are.
        const bytes = new Uint8Array(8);
        new DataView(bytes.buffer).setBigUint64(0, BigInt(n));
        bytes[0] = 0x01;
        return bytes;
    };
    const length = parts => parts.reduce((sum, part) => sum + part.length, 0);
    const element = (id, ...content) => {
        const parts = content.flat(Infinity);
        return [Uint8Array.from(id), size(length(parts)), ...parts];
    };
    const unsigned = n => {
        const bytes = new Uint8Array(8);
        new DataView(bytes.buffer).setBigUint64(0, BigInt(Math.round(n)));
        return bytes;
    };
    const float = x => {
        const bytes = new Uint8Array(8);
        new DataView(bytes.buffer).setFloat64(0, x);
        return bytes;
    };
    const text = s => new TextEncoder().encode(s);
    // Ticks of the file's clock in a second: a frame's time is whole
    // ticks to within a twentieth of a millisecond at any frame rate.
    const TICKS = 10000;

    // The file for `chunks`, each `{ key, data }` and frame n of a clip
    // of `rate` frames a second, `width` by `height` pixels, in the
    // colours `colour` (a `VideoColorSpace` as JSON, from the encoder).
    // A cluster starts at every key frame, and the cues, which come
    // before the clusters, say where each is, so a player can seek.
    const webm = ({ chunks, rate, width, height, codec, colour }) => {
        const at = n => Math.round(n * TICKS / rate);
        // The numbers of ISO/IEC 23001-8, which Matroska's Colour takes.
        const matrix = { rgb: 0, bt709: 1, bt470bg: 5, smpte170m: 6 }[colour?.matrix];
        const transfer = { bt709: 1, smpte170m: 6, 'iec61966-2-1': 13 }[colour?.transfer];
        const primaries = { bt709: 1, bt470bg: 5, smpte170m: 6 }[colour?.primaries];
        const header = element([0x1A, 0x45, 0xDF, 0xA3],
            element([0x42, 0x86], unsigned(1)),
            element([0x42, 0xF7], unsigned(1)),
            element([0x42, 0xF2], unsigned(4)),
            element([0x42, 0xF3], unsigned(8)),
            element([0x42, 0x82], text('webm')),
            element([0x42, 0x87], unsigned(4)),
            element([0x42, 0x85], unsigned(2)));
        const info = element([0x15, 0x49, 0xA9, 0x66],
            element([0x2A, 0xD7, 0xB1], unsigned(1e9 / TICKS)),
            element([0x44, 0x89], float(at(chunks.length))),
            element([0x4D, 0x80], text('flightsim')),
            element([0x57, 0x41], text('flightsim')));
        const tracks = element([0x16, 0x54, 0xAE, 0x6B],
            element([0xAE],
                element([0xD7], unsigned(1)),
                element([0x73, 0xC5], unsigned(1)),
                element([0x83], unsigned(1)),
                element([0x9C], unsigned(0)),
                element([0x86], text(codec)),
                element([0x23, 0xE3, 0x83], unsigned(1e9 / rate)),
                element([0xE0],
                    element([0xB0], unsigned(width)),
                    element([0xBA], unsigned(height)),
                    element([0x55, 0xB0],
                        matrix === undefined ? [] : element([0x55, 0xB1], unsigned(matrix)),
                        colour?.fullRange === undefined || colour.fullRange === null ? [] : element([0x55, 0xB9], unsigned(colour.fullRange ? 2 : 1)),
                        transfer === undefined ? [] : element([0x55, 0xBA], unsigned(transfer)),
                        primaries === undefined ? [] : element([0x55, 0xBB], unsigned(primaries))))));
        const clusters = [];
        chunks.forEach((chunk, n) => {
            if (chunk.key || clusters.length === 0) clusters.push({ first: n, blocks: [] });
            const cluster = clusters.at(-1);
            const head = new Uint8Array(4);
            head[0] = 0x81;
            new DataView(head.buffer).setInt16(1, at(n) - at(cluster.first));
            head[3] = chunk.key ? 0x80 : 0;
            cluster.blocks.push(element([0xA3], head, chunk.data));
        });
        const written = clusters.map(cluster => element([0x1F, 0x43, 0xB6, 0x75],
            element([0xE7], unsigned(at(cluster.first))), cluster.blocks));
        const cues = places => element([0x1C, 0x53, 0xBB, 0x6B], clusters.map((cluster, i) =>
            element([0xBB],
                element([0xB3], unsigned(at(cluster.first))),
                element([0xB7], element([0xF7], unsigned(1)), element([0xF1], unsigned(places[i]))))));
        // A cluster's place is counted from the start of the segment's
        // content, and the cues are as long whatever places they hold.
        let place = length(info) + length(tracks) + length(cues(clusters.map(() => 0)));
        const places = written.map(cluster => { const here = place; place += length(cluster); return here; });
        const segment = element([0x18, 0x53, 0x80, 0x67], info, tracks, cues(places), written);
        const file = new Uint8Array(length(header) + length(segment));
        let offset = 0;
        for (const part of [...header, ...segment]) { file.set(part, offset); offset += part.length; }
        return file;
    };

    // Counts how the luma of decoded frames changes from one to the
    // next: what `gallery::temporal` makes the clip's record from.
    const meter = () => {
        const change = new Array(256).fill(0);
        const flicker = new Array(511).fill(0);
        const state = { frames: 0, width: 0, height: 0, identical: 0, flickering: 0, change, flicker, means: [], before: null, last: null };
        // More than this, in half levels, makes a pixel count as
        // flickering: `gallery::FLICKERING`.
        const FLICKERING = 16;
        state.push = (luma, width, height) => {
            const { before, last } = state;
            if (last) {
                let differ = 0;
                for (let i = 0; i < luma.length; i += 1) {
                    const d = Math.abs(luma[i] - last[i]);
                    change[d] += 1;
                    differ |= d;
                }
                state.identical += differ === 0 ? 1 : 0;
            }
            if (before) {
                let sum = 0;
                for (let i = 0; i < luma.length; i += 1) {
                    const d = Math.abs(before[i] + luma[i] - 2 * last[i]);
                    flicker[d] += 1;
                    sum += d;
                    state.flickering += d > FLICKERING ? 1 : 0;
                }
                state.means.push(sum / 2 / luma.length);
            }
            state.before = last;
            state.last = luma;
            state.frames += 1;
            state.width = width;
            state.height = height;
        };
        return state;
    };

    // The video encoders this browser offers, of those a clip could use:
    // for the build's log, which then says what there was to choose from.
    window.flightsimEncoders = async (width, height, rate) => {
        const codecs = ['vp09.00.40.08', 'vp09.01.40.08', 'av01.0.08M.08', 'av01.1.08H.08', 'avc1.640028', 'avc1.F40028', 'vp8', 'hvc1.1.6.L120.B0'];
        const offered = [];
        for (const codec of codecs) {
            for (const hardwareAcceleration of ['prefer-software', 'prefer-hardware']) {
                for (const bitrateMode of ['quantizer', 'variable']) {
                    const config = { codec, width, height, framerate: rate, bitrateMode, hardwareAcceleration, bitrate: 50e6 };
                    const answer = await VideoEncoder.isConfigSupported(config).catch(() => ({ supported: false }));
                    if (answer.supported) offered.push([codec, hardwareAcceleration.slice(7), bitrateMode].join(' '));
                }
            }
        }
        return offered.join(', ');
    };

    // A frame as a PNG file.
    const png = async frame => {
        const canvas = new OffscreenCanvas(frame.displayWidth, frame.displayHeight);
        canvas.getContext('2d').drawImage(frame, 0, 0);
        frame.close();
        return new Uint8Array(await (await canvas.convertToBlob({ type: 'image/png' })).arrayBuffer());
    };

    // Films `frames` frames, `rate` to a second, and encodes them as
    // `codec` (a WebCodecs codec string; `container` is its name in
    // Matroska) at the constant `quantizer`, `latency` being the
    // encoder's `latencyMode`. Leaves the file in `flightsimClip`, and
    // the frames numbered in `stills` as PNG files in `flightsimStills`,
    // [number, bytes] in that order, and gives, as JSON, the meter's
    // counts and where the time went, ms.
    window.flightsimFilm = async ({ frames, rate, codec, container, quantizer, latency, stills = [] }) => {
        const view = document.getElementById('view');
        const spent = {
            settling: 0, settling_frames: 0, settling_calls: 0, first_draw: 0,
            drawing: 0, terrain: 0, framing: 0, queue: 0, gathering: 0, flushing: 0, measuring: 0, decoding: 0, muxing: 0,
        };
        let failed = null;
        const check = () => { if (failed) throw failed; };
        const chunks = [];
        const pictures = [];
        let colour = null;
        const measured = meter();
        // Decoded frames are measured one after another, in order.
        let measuring = Promise.resolve();
        const decoder = new VideoDecoder({
            output: decoded => {
                measuring = measuring.then(async () => {
                    const begun = performance.now();
                    // What the encoder made of the canvas's colours, as
                    // its own decoder reads them back from the stream.
                    colour ??= decoded.colorSpace?.toJSON?.() ?? null;
                    const pixels = new Uint8Array(decoded.allocationSize());
                    const [luma] = await decoded.copyTo(pixels);
                    const { width, height } = decoded.visibleRect;
                    decoded.close();
                    const plane = new Uint8Array(width * height);
                    for (let y = 0; y < height; y += 1) {
                        plane.set(pixels.subarray(luma.offset + y * luma.stride, luma.offset + y * luma.stride + width), y * width);
                    }
                    measured.push(plane, width, height);
                    spent.measuring += performance.now() - begun;
                }).catch(e => { failed = e; });
            },
            error: e => { failed = e; },
        });
        const encoder = new VideoEncoder({
            output: (chunk, metadata) => {
                if (metadata?.decoderConfig) {
                    decoder.configure({ ...metadata.decoderConfig, optimizeForLatency: true });
                }
                const data = new Uint8Array(chunk.byteLength);
                chunk.copyTo(data);
                chunks.push({ key: chunk.type === 'key', data });
                decoder.decode(chunk);
            },
            error: e => { failed = e; },
        });
        encoder.configure({
            codec, width: view.width, height: view.height, framerate: rate,
            bitrateMode: 'quantizer', latencyMode: latency, hardwareAcceleration: 'prefer-software',
        });
        // The GPU's time for each frame of the clip that was timed, as
        // [frame, ms], or null where it is not measured.
        const timed = window.flightsimGpuTimes() === null ? null : [];
        const gather = () => { if (timed) timed.push(...window.flightsimGpuTimes()); };
        const family = codec.startsWith('vp09') ? 'vp9' : codec.startsWith('av01') ? 'av1' : codec.startsWith('avc') ? 'avc' : null;
        for (let n = 0; n < frames; n += 1) {
            if (n > 0) document.body.dataset.steps = '1';
            const begun = performance.now();
            let drew = 0, calls = 0;
            for (;;) {
                const before = performance.now();
                const keep = window.flightsimFrame();
                drew += performance.now() - before;
                calls += 1;
                if (keep) { if (n === 0) spent.first_draw = performance.now() - before; break; }
                check();
                await drawn();
            }
            gather();
            if (n === 0) { spent.settling = performance.now() - begun; spent.settling_frames = drew; spent.settling_calls = calls; }
            else { spent.drawing += drew; spent.terrain += performance.now() - begun - drew; }
            // In the task that drew it: the canvas still holds the frame.
            const framing = performance.now();
            const frame = new VideoFrame(view, { timestamp: Math.round(n * 1e6 / rate), duration: Math.round(1e6 / rate) });
            if (stills.includes(n)) pictures.push(png(frame.clone()).then(bytes => [n, bytes]));
            // A key frame a second, so that a player can seek.
            encoder.encode(frame, { keyFrame: n % rate === 0, ...(family ? { [family]: { quantizer } } : {}) });
            frame.close();
            spent.framing += performance.now() - framing;
            const queued = performance.now();
            while (encoder.encodeQueueSize > QUEUED) {
                check();
                await new Promise(taken => encoder.addEventListener('dequeue', taken, { once: true }));
            }
            spent.queue += performance.now() - queued;
        }
        // The last frames' times arrive once the GPU has drawn them.
        const gathering = performance.now();
        for (let tries = 0; timed && timed.length < frames && tries < 20; tries += 1) {
            await drawn();
            gather();
        }
        spent.gathering = performance.now() - gathering;
        const flushing = performance.now();
        await encoder.flush();
        check();
        spent.flushing = performance.now() - flushing;
        const decoding = performance.now();
        await decoder.flush();
        await measuring;
        check();
        spent.decoding = performance.now() - decoding;
        encoder.close();
        decoder.close();
        window.flightsimStills = await Promise.all(pictures);
        const muxing = performance.now();
        window.flightsimClip = webm({ chunks, rate, width: view.width, height: view.height, codec: container, colour });
        spent.muxing = performance.now() - muxing;
        const marks = Object.fromEntries(performance.getEntriesByType('mark')
            .filter(mark => mark.name.startsWith('flightsim:')).map(mark => [mark.name.slice(10), mark.startTime]));
        const requests = performance.getEntriesByType('resource');
        return JSON.stringify({
            marks, spent, colour,
            gpu_ms: timed, canvas: [view.width, view.height],
            bytes: window.flightsimClip.length,
            stills: window.flightsimStills.map(([n, bytes]) => [n, bytes.length]),
            key_frames: chunks.filter(chunk => chunk.key).length,
            requests: requests.length,
            fetched: requests.reduce((sum, request) => sum + request.encodedBodySize, 0),
            last_request: requests.reduce((last, request) => Math.max(last, request.responseEnd), 0),
            counts: {
                frames: measured.frames, width: measured.width, height: measured.height, identical: measured.identical,
                flickering: measured.flickering, change: measured.change, flicker: measured.flicker, means: measured.means,
            },
        });
    };
    return true;
})()
