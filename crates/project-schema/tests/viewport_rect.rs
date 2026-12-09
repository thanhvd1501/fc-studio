use project_schema::ViewportRect;

fn rect(x: f64, y: f64, width: f64, height: f64, dpi_scale: f64) -> ViewportRect {
    ViewportRect {
        x,
        y,
        width,
        height,
        dpi_scale,
    }
}

#[test]
fn viewport_contract_serializes_camel_case_and_preserves_fractional_geometry() {
    let viewport = rect(10.25, 20.5, 320.25, 180.5, 1.25);
    let value = serde_json::to_value(viewport).expect("viewport serializes");
    assert_eq!(value["dpiScale"], 1.25);
    assert!(value.get("dpi_scale").is_none());
    assert_eq!(
        serde_json::from_value::<ViewportRect>(value).unwrap(),
        viewport
    );
    assert!(viewport.validate().is_ok());
}

#[test]
fn viewport_rejects_non_finite_coordinates_dimensions_and_invalid_dpi() {
    for viewport in [
        rect(f64::NAN, 0.0, 10.0, 10.0, 1.0),
        rect(0.0, f64::INFINITY, 10.0, 10.0, 1.0),
        rect(0.0, 0.0, f64::INFINITY, 10.0, 1.0),
        rect(0.0, 0.0, 10.0, -1.0, 1.0),
        rect(0.0, 0.0, 10.0, 10.0, 0.0),
        rect(0.0, 0.0, 10.0, 10.0, f64::NAN),
    ] {
        assert!(
            viewport.validate().is_err(),
            "invalid viewport {viewport:?}"
        );
    }
}

#[test]
fn viewport_clips_fractional_dpi_and_offscreen_edges_to_surface_bounds() {
    assert_eq!(
        rect(10.25, 20.5, 100.0, 50.0, 1.25).physical_clip(500, 500),
        Some((12, 25, 126, 64))
    );
    assert_eq!(
        rect(-8.0, -5.0, 20.0, 10.0, 1.5).physical_clip(500, 500),
        Some((0, 0, 18, 8))
    );
    assert_eq!(
        rect(9.0, 9.0, 10.0, 10.0, 1.0).physical_clip(12, 12),
        Some((9, 9, 3, 3))
    );
    assert_eq!(rect(0.0, 0.0, 0.0, 10.0, 1.0).physical_clip(10, 10), None);
}
