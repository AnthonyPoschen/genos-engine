//! Show the opening document's controls before the viewport pipelines are ready.
use genos_editor_dock::Editor;
use genos_render::ScreenRect;

pub fn desktop_font(editor: &mut Editor) {
    editor.set_workspace_font(&genos_ui::desktop_face());
}

pub fn overlay(editor: &mut Editor) -> Vec<ScreenRect> {
    let paint = editor.paint();
    let view = paint.viewport;
    let mut rects: Vec<_> = paint
        .rects
        .into_iter()
        .map(|p| ScreenRect {
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            color: p.color,
        })
        .collect();
    if view.w > 0.0 && view.h > 0.0 {
        rects.insert(0, ScreenRect {
            x: view.x,
            y: view.y,
            w: view.w,
            h: view.h,
            color: [0.078, 0.09, 0.11],
        });
        let (label, width) = genos_ui::small_text("Preparing viewport...", 0.0, 0.0, [0.78, 0.82, 0.88]);
        if view.w > width && view.h > 18.0 {
            let scale = if view.w > width * 2.0 + 32.0 && view.h > 60.0 { 2.0 } else { 1.0 };
            let left = (view.x + (view.w - scale * width) * 0.5).round();
            let top = (view.y + view.h * 0.5).round() - scale * 4.0;
            rects.extend(label.into_iter().map(|p| ScreenRect {
                x: left + scale * p.x,
                y: top + scale * p.y,
                w: scale * p.w,
                h: scale * p.h,
                color: p.color,
            }));
        }
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_preserves_panels_and_centers_status_in_the_viewport() {
        let mut editor = Editor::workspace();
        for size in [[1280.0, 720.0], [900.0, 600.0]] {
            editor.set_viewport(size);
            let frame = editor.paint();
            let view = frame.viewport;
            let rectangles = overlay(&mut editor);
            assert!(!frame.rects.is_empty());
            for (source, opening) in frame.rects.iter().zip(&rectangles[1..]) {
                assert_eq!(
                    [source.x, source.y, source.w, source.h],
                    [opening.x, opening.y, opening.w, opening.h]
                );
                assert_eq!(source.color, opening.color);
            }
            let status = &rectangles[frame.rects.len() + 1..];
            assert_ne!(status, []);
            for rect in status {
                assert!(rect.x >= view.x && rect.x + rect.w <= view.x + view.w);
                assert!((rect.y - (view.y + view.h * 0.5)).abs() < 20.0);
            }
        }
    }
}
