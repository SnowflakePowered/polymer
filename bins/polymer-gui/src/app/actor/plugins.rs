use super::GuiActor;
use crate::baseui::PluginList;
use actix::{Context, Handler, ResponseFuture};
use polymer_composition::overlay::OverlayPrompt;
use polymer_runtime::frontend::themes::ManagePlugins;

impl Handler<ManagePlugins> for GuiActor {
    type Result = ResponseFuture<Result<(), String>>;
    fn handle(&mut self, message: ManagePlugins, _: &mut Context<Self>) -> Self::Result {
        let (reply, dismissed) = tokio::sync::oneshot::channel();
        let mut plugins = PluginList::new(message.packages, tokio::runtime::Handle::current());
        plugins.open_resources(message.owner);
        let shown = self.state.with(|state| {
            state.show_prompt(
                message.window,
                OverlayPrompt {
                    title: "Plugins".to_owned(),
                    message: String::new(),
                    choices: Vec::new(),
                    selected: 0,
                    confirm: String::new(),
                    cancel: "Done".to_owned(),
                    panel: Some(Box::new(plugins)),
                    reply: Box::new(move |_| {
                        let _ = reply.send(());
                    }),
                },
            );
            Ok(())
        });
        Box::pin(async move {
            shown?;
            let _ = dismissed.await;
            Ok(())
        })
    }
}
