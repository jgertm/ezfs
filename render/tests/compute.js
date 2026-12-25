// Runs the compute shader `code` over the words `input` on the page's
// WebGPU device and gives what `gather` makes of the bytes it wrote. The
// input is the shader's binding 0 of group 0, the output, of `output`
// words, its binding 1. `bindings` gives the entries of each group beside
// these two.
async ({code, input, output, workgroups}, bindings, gather) => {
    const adapter = await navigator.gpu.requestAdapter();
    const device = await adapter.requestDevice();
    device.pushErrorScope('validation');
    const module = device.createShaderModule({code});
    const messages = (await module.getCompilationInfo()).messages.filter(m => m.type === 'error');
    if (messages.length) throw new Error(messages.map(m => `${m.lineNum}: ${m.message}`).join('; '));
    const pipeline = await device.createComputePipelineAsync({layout: 'auto', compute: {module, entryPoint: 'main'}});
    const words = new Uint32Array(input);
    const inBuffer = device.createBuffer({size: words.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST});
    device.queue.writeBuffer(inBuffer, 0, words);
    const size = output * 4;
    const outBuffer = device.createBuffer({size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC});
    const read = device.createBuffer({size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST});
    const [first = [], ...others] = await bindings(device);
    const groups = [
        [{binding: 0, resource: {buffer: inBuffer}}, {binding: 1, resource: {buffer: outBuffer}}, ...first],
        ...others,
    ];
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass();
    pass.setPipeline(pipeline);
    groups.forEach((entries, n) => {
        pass.setBindGroup(n, device.createBindGroup({layout: pipeline.getBindGroupLayout(n), entries}));
    });
    pass.dispatchWorkgroups(workgroups);
    pass.end();
    encoder.copyBufferToBuffer(outBuffer, 0, read, 0, size);
    device.queue.submit([encoder.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    const error = await device.popErrorScope();
    if (error) throw new Error(error.message);
    return gather(read.getMappedRange());
}
