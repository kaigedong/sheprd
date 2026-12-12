//! A new space with an ACP program in place of the usual shell.
use super::*;

pub(in crate::control::server) struct ChatSpace {
    index: usize,
    plan: Plan,
    pub(in crate::control::server) host: Host,
}

impl ChatSpace {
    pub(in crate::control::server) fn plan(
        view: &SheprdWindow,
        caller: &Caller,
        label: String,
        cx: &App,
    ) -> Result<Self, Response> {
        let (index, target) = capture_target(view, caller)?;
        // An app-kept space can launch ACP directly on Herdr 2 or tmux.
        // Herdr 1 creates a shell with every workspace.
        let backend = caller
            .terminal_id
            .as_deref()
            .and_then(|id| sheprd_backend::TerminalId::new(id).ok())
            .map(|id| TerminalBackend::owner(&id))
            .unwrap_or(match view.config.terminal_backend {
                TerminalBackend::Tmux => TerminalBackend::Tmux,
                _ => TerminalBackend::Core,
            });
        let args = validate(CreateArgs {
            cwd: None,
            label: Some(label),
            backend: Some(backend),
            focus: false,
        })?;
        let (mut plan, _) = prepare_for_target(view, target, args, cx)?;
        // Following a caller's backend does not change their preference.
        plan.explicit = false;
        Ok(Self {
            index,
            plan,
            host: Host::of(&crate::browser::scope(&view.endpoints[index])),
        })
    }

    pub(in crate::control::server) fn start(
        self,
        view: &mut SheprdWindow,
        spawn: Spawn,
        window: &mut Window,
        cx: &mut Context<SheprdWindow>,
    ) -> Result<KeptWait, Response> {
        start_kept(view, self.index, self.plan, spawn, window, cx)
    }
}
