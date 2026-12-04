//! GPU load for the stress test: a compute shader full of multiply-adds, sent
//! over and over to the fastest GPU (Vulkan, or Metal on the Mac, through wgpu).
use std::sync::atomic::{AtomicBool, Ordering};

const SHADER: &str = r#"
@group(0) @binding(0) var<storage, read_write> data: array<vec4<f32>>;

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    var a = data[i];
    var b = vec4<f32>(0.9999, 1.0001, 0.99995, 1.00005);
    let c = vec4<f32>(0.0001, -0.0001, 0.00005, -0.00005);
    for (var k = 0u; k < 1024u; k = k + 1u) {
        a = fma(a, b, c);
        b = fma(b, a, -c);
        a = fma(a, b, c);
        b = fma(b, a, -c);
    }
    data[i] = a + b;
}
"#;

/// Elements in the buffer (vec4 of f32: 16 bytes each), 64 MB.
const N: u32 = 4 << 20;

/// Loads the GPU until `stop`; `named` gets the adapter's name once it is found.
pub fn run(stop: &AtomicBool, named: impl FnOnce(String)) -> Result<(), String> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, ..Default::default() });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| format!("nenhuma GPU disponível ({e})"))?;
    let info = adapter.get_info();
    named(format!("{} ({:?})", info.name, info.backend));
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("markii-stress"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| format!("a GPU recusou o teste ({e})"))?;
    let max = device.limits().max_storage_buffer_binding_size as u64;
    let n = (N as u64).min(max / 16) as u32 / 256 * 256;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
    let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: n as u64 * 16, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }],
    });
    // 16384 workgroups: under the 65535 limit per dimension
    let groups = (n / 256).min(65535);
    while !stop.load(Ordering::Relaxed) {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(groups, 1, 1);
        }
        queue.submit([enc.finish()]);
        // wait for it, so the queue never holds more than one batch (stops fast)
        let _ = device.poll(wgpu::PollType::Wait);
    }
    Ok(())
}
