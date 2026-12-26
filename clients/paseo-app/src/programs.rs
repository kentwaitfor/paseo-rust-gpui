//! The editors and other programs on this Mac or Linux device.

use std::path::Path;

use gpui::{App, AppContext as _, Task};
use paseo_editor_launcher::{Device, start};
use paseo_editors::{Launch, Offer, Refusal, Request};
use paseo_screens::Programs;

/// With the variables of the app itself.
#[derive(Default)]
pub(crate) struct Installed(Device);

impl Installed {
    fn carry_out(
        &self,
        plan: impl FnOnce(&Device) -> Result<Launch, Refusal> + Send + 'static,
        cx: &App,
    ) -> Task<Result<(), String>> {
        let device = self.0.clone();
        let planned = cx.background_spawn(async move {
            match plan(&device).map_err(|refusal| refusal.to_string())? {
                Launch::Start {
                    command,
                    arguments,
                    environment,
                } => {
                    let started = start(&command, &arguments, &environment);
                    started.map(|()| None).map_err(|why| why.to_string())
                }
                launch => Ok(Some(launch)),
            }
        });
        cx.spawn(async move |cx| {
            let left = planned.await?;
            cx.update(|cx| match left {
                Some(Launch::Open(path)) => cx.open_with_system(Path::new(&path)),
                Some(Launch::Reveal(path)) => cx.reveal_path(Path::new(&path)),
                Some(Launch::Start { .. }) | None => {}
            });
            Ok(())
        })
    }
}

impl Programs for Installed {
    fn offered(&self, workspace: Option<String>, cx: &App) -> Task<Option<Vec<Offer>>> {
        let device = self.0.clone();
        cx.background_spawn(async move {
            let offered = device.offered(workspace.as_deref());
            offered
                .inspect_err(|why| crate::say(&format!("Editors were not looked for: {why}")))
                .ok()
        })
    }

    fn open(&self, program: &str, request: Request, cx: &App) -> Task<Result<(), String>> {
        let program = program.to_owned();
        self.carry_out(move |device| device.launch(&program, &request), cx)
    }

    fn open_by_default(&self, path: String, cx: &App) -> Task<Result<(), String>> {
        self.carry_out(move |device| device.open_by_default(&path), cx)
    }
}
