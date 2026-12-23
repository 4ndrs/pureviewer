use eframe::egui::{self, Context, RawInput, Ui};

// Tests inspect a frame without a renderer. Keep texture updates available
// for assertions, then explicitly discard them as required by egui.
pub struct TestOutput(egui::FullOutput);

impl TestOutput {
    pub fn uploads(&self) -> impl Iterator<Item = (egui::TextureId, &egui::epaint::ImageDelta)> {
        self.textures_delta
            .set
            .iter()
            .flat_map(|(&id, deltas)| deltas.iter().map(move |delta| (id, delta)))
    }
}

impl std::ops::Deref for TestOutput {
    type Target = egui::FullOutput;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for TestOutput {
    fn drop(&mut self) {
        self.0.textures_delta.clear();
    }
}

pub trait TestContext {
    fn test_ui(&self, input: RawInput, draw: impl FnMut(&mut Ui)) -> TestOutput;
    fn test_pass(&self, input: RawInput, draw: impl FnMut(&Context)) -> TestOutput;
}

impl TestContext for Context {
    fn test_ui(&self, input: RawInput, draw: impl FnMut(&mut Ui)) -> TestOutput {
        TestOutput(self.run_ui(input, draw))
    }

    fn test_pass(&self, input: RawInput, draw: impl FnMut(&Context)) -> TestOutput {
        TestOutput(self.run_pass(input, draw))
    }
}
