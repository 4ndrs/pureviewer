pub fn fit(image: [f32; 2], bounds: [f32; 2]) -> [f32; 2] {
    let scale = (bounds[0] / image[0]).min(bounds[1] / image[1]).min(1.0);
    image.map(|side| side * scale)
}

pub fn initial_size(image: [f32; 2], pixels_per_point: f32, display: [f32; 2]) -> [f32; 2] {
    fit(
        image.map(|side| side / pixels_per_point),
        display.map(|side| side * 0.9),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_responds_to_resize_without_enlarging() {
        let image = [800., 400.];
        assert_eq!(fit(image, [400., 600.]), [400., 200.]);
        assert_eq!(fit(image, [600., 100.]), [200., 100.]);
        assert_eq!(fit(image, [1200., 800.]), image);
    }
    #[test]
    fn window_uses_physical_pixels_and_leaves_display_margin() {
        assert_eq!(initial_size([800., 400.], 2., [1000., 800.]), [400., 200.]);
        assert_eq!(
            initial_size([4000., 2000.], 2., [1000., 800.]),
            [900., 450.]
        );
    }
}
