use polymer_renderer::{
    CompositingPlan, ShaderViewport, SurfacePlacement, layout::Rect, renderer::shader::ShaderCanvas,
};

#[test]
fn shader_input_resizes_the_composed_image_without_moving_the_viewport() {
    let mut left = SurfacePlacement::new(1, 1, Rect::new(64, 32, 640, 960), 0.0);
    let mut right = SurfacePlacement::new(2, 2, Rect::new(704, 32, 640, 960), 0.0);
    left.content.source = [0.0, 0.0, 0.5, 1.0];
    right.content.source = [0.5, 0.0, 1.0, 1.0];
    for surface in [&mut left, &mut right] {
        surface.content.shader_input = Some([256, 224]);
    }
    let plan = CompositingPlan::new([0.0; 4], vec![left, right]);
    let canvas = ShaderCanvas::new(&plan, 1.0, (1408, 1024), ShaderViewport::Content).unwrap();
    assert_eq!(canvas.canvas, (256, 224));
    assert_eq!(canvas.output, (1280, 960));
    assert_eq!(canvas.viewport, [64.0, 32.0, 1344.0, 992.0]);
    let mut surfaces = canvas.plan.placements();
    let first = surfaces.next().unwrap();
    let second = surfaces.next().unwrap();
    assert_eq!(first.content.destination, [0.0, 0.0, 128.0, 224.0]);
    assert_eq!(second.content.destination, [128.0, 0.0, 256.0, 224.0]);
    assert_eq!(first.content.source, left.content.source);
    assert_eq!(second.content.source, right.content.source);
    let bezel = ShaderCanvas::new(&plan, 1.0, (1408, 1024), ShaderViewport::Element).unwrap();
    assert_eq!(bezel.plan, canvas.plan);
    assert_eq!(bezel.output, (1408, 1024));
}
