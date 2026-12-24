use eframe::egui::{Color32, Mesh, Rect, TextureId, Vec2, pos2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rotation(u8);

impl Rotation {
    pub fn clockwise_turns(self) -> u8 {
        self.0
    }
    pub fn turn(&mut self, turn: Turn) {
        let clockwise = match turn {
            Turn::Left => 3,
            Turn::Right => 1,
        };
        self.0 = (self.0 + clockwise) % 4;
    }

    pub fn size(self, image: Vec2) -> Vec2 {
        if self.0 % 2 == 1 {
            Vec2::new(image.y, image.x)
        } else {
            image
        }
    }

    pub fn mesh(self, texture: TextureId, target: Rect) -> Mesh {
        let mut mesh = Mesh::with_texture(texture);
        mesh.add_rect_with_uv(
            target,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
        // Sample the EXIF-oriented texture by inverting each clockwise turn.
        for vertex in &mut mesh.vertices {
            for _ in 0..self.0 {
                vertex.uv = pos2(vertex.uv.y, 1. - vertex.uv.x);
            }
        }
        mesh
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Rect, TextureId, pos2, vec2};
    use std::path::Path;
    #[test]
    fn clockwise_turn_samples_the_already_mirrored_corners() {
        let pixels = crate::loading::load(Path::new("tests/images/corners-mirror.png"), 3).unwrap();
        let size = vec2(pixels.width() as f32, pixels.height() as f32);
        let mut rotation = Rotation::default();
        rotation.turn(Turn::Right);
        assert_eq!(rotation.size(size), vec2(2., 3.));
        let target = Rect::from_min_size(pos2(0., 0.), rotation.size(size));
        let mesh = rotation.mesh(TextureId::default(), target);
        let corners = [
            target.left_top(),
            target.right_top(),
            target.left_bottom(),
            target.right_bottom(),
        ]
        .map(|pos| {
            let uv = mesh
                .vertices
                .iter()
                .find(|vertex| vertex.pos == pos)
                .unwrap()
                .uv;
            pixels.get_pixel((uv.x * 2.) as u32, uv.y as u32)[0]
        });
        assert_eq!(corners, [60, 30, 40, 10]);
        rotation.turn(Turn::Left);
        assert_eq!(rotation, Rotation::default());
        for _ in 0..4 {
            rotation.turn(Turn::Left);
        }
        assert_eq!(rotation, Rotation::default());
    }
}
