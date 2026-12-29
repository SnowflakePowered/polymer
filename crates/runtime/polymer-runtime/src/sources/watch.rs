use super::SourceActor;
use actix::{Addr, AsyncContext, Context, Handler, Message, SpawnHandle};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher, event::ModifyKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Message)]
#[rtype(result = "()")]
struct SourceChanged {
    id: Uuid,
    rescan: bool,
    paths: Vec<PathBuf>,
}

pub(super) struct SourceWatch {
    _watcher: RecommendedWatcher,
    pending: HashMap<PathBuf, Instant>,
    rescan: bool,
    timer: Option<SpawnHandle>,
}

impl SourceWatch {
    const QUIET: Duration = Duration::from_secs(2);

    pub fn start(id: Uuid, root: &Path, actor: Addr<SourceActor>) -> Result<Self, String> {
        let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
            let (rescan, paths) = match result {
                Ok(mut event) if !event.need_rescan() => {
                    match event.kind {
                        EventKind::Access(_) => return,
                        EventKind::Modify(
                            ModifyKind::Data(_) | ModifyKind::Metadata(_) | ModifyKind::Any,
                        ) => {
                            event.paths.retain(|path| !path.is_dir());
                        }
                        _ => {}
                    }
                    if event.paths.is_empty() {
                        return;
                    }
                    (false, event.paths)
                }
                _ => (true, Vec::new()),
            };
            actor.do_send(SourceChanged { id, rescan, paths });
        })
        .map_err(|error| error.to_string())?;
        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            _watcher: watcher,
            pending: HashMap::new(),
            rescan: false,
            timer: None,
        })
    }
}

impl Handler<SourceChanged> for SourceActor {
    type Result = ();

    fn handle(&mut self, change: SourceChanged, ctx: &mut Context<Self>) {
        let id = change.id;
        let Some(watch) = self.watches.get_mut(&id) else {
            return;
        };
        watch.rescan |= change.rescan;
        let deadline = Instant::now() + SourceWatch::QUIET;
        watch
            .pending
            .extend(change.paths.into_iter().map(|path| (path, deadline)));
        watch.timer.get_or_insert_with(|| {
            ctx.run_later(SourceWatch::QUIET, move |actor, ctx| {
                actor.flush_changes(id, ctx)
            })
        });
    }
}

impl SourceActor {
    fn flush_changes(&mut self, id: Uuid, ctx: &mut Context<Self>) {
        let Some(watch) = self.watches.get_mut(&id) else {
            return;
        };
        if watch.timer != Some(ctx.handle()) {
            return;
        }
        let now = Instant::now();
        for (path, _) in watch.pending.extract_if(|_, deadline| *deadline <= now) {
            self.reconciler.request(path);
        }
        watch.timer = watch.pending.values().min().map(|deadline| {
            ctx.run_later(
                deadline.saturating_duration_since(Instant::now()),
                move |actor, ctx| actor.flush_changes(id, ctx),
            )
        });
        if std::mem::take(&mut watch.rescan)
            && let Some(source) = self.sources.iter().find(|source| source.id == id)
        {
            self.scan(&source.clone(), ctx);
        }
    }
}
