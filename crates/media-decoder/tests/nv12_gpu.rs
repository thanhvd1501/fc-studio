//! Optional hardware test: invoke with `cargo test -p media-decoder --test nv12_gpu -- --ignored`.

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows DX12 adapter"]
fn nv12_upload_and_bt709_shader_validate_on_dx12() -> Result<(), Box<dyn std::error::Error>> {
    use media_decoder::gpu::{Nv12Textures, NV12_TO_LINEAR_WGSL};

    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or("no DX12 adapter available")?;
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default(), None))?;
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    // Six bytes per row deliberately exercise unaligned Queue::write_texture rows.
    let planes = Nv12Textures::new(&device, 6, 4)?;
    assert_eq!(planes.y.format(), wgpu::TextureFormat::R8Unorm);
    assert_eq!(planes.uv.format(), wgpu::TextureFormat::Rg8Unorm);
    assert_eq!(planes.y.size().width, 6);
    assert_eq!(planes.uv.size().width, 3);
    assert_eq!(planes.uv.size().height, 2);
    planes.upload(&queue, &[16; 24], &[128; 12])?;
    planes.upload(&queue, &[235; 24], &[128; 12])?;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("NV12 BT.709 validation"),
        source: wgpu::ShaderSource::Wgsl(format!(
            "{NV12_TO_LINEAR_WGSL}\n@compute @workgroup_size(1) fn main() {{ let color = nv12_to_linear(16.0 / 255.0, vec2<f32>(128.0 / 255.0)); }}"
        ).into()),
    });
    let _pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("NV12 conversion validation"),
        layout: None,
        module: &shader,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    queue.submit([]);
    device.poll(wgpu::Maintain::Wait);
    if let Some(error) = pollster::block_on(device.pop_error_scope()) {
        return Err(error.into());
    }
    Ok(())
}
