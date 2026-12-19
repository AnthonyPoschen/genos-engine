use genos_render::Renderer;
use genos_window::{Lifecycle, ShutdownDevice, Window};

#[test]
fn present_pixels_across_resize() -> Result<(), String> {
    let mut window = Window::open_proof(320, 180)?;
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)?;
    let mut owner = Lifecycle::new(window, renderer, permit);
    let renderer = &mut *owner.device;
    for (width, height) in [(320, 180), (480, 270), (320, 180)] {
        renderer.resize(width, height)?;
        let (w, h) = renderer.picture_extent();
        let count = usize::try_from(w * h).map_err(|_| "frame too large")?;
        let mut data = [0, 0, 255, 255].repeat(count);
        let split = data.len() / 8 * 4;
        for pixel in data[split..].as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[255, 0, 0, 255]);
        }
        let before = renderer.frames_presented();
        assert!(renderer.present_pixels(w, h, &data[4..]).is_err());
        for _ in 0..2 {
            owner.window.pump();
            renderer.present_pixels(w, h, &data)?;
        }
        let warm = renderer.vk_traffic();
        for _ in 0..3 {
            owner.window.pump();
            renderer.present_pixels(w, h, &data)?;
        }
        let traffic = renderer.vk_traffic().since(&warm);
        eprintln!("pixels {w}x{h} {}", traffic.line());
        assert_eq!((traffic.map_mem, traffic.unmap_mem), (0, 0));
        assert_eq!(renderer.frames_presented(), before + 5);
    }
    Ok(())
}
