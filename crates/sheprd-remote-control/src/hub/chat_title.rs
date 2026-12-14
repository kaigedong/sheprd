//! Run a naming session without queuing a turn in the source chat.

use crate::hub::row_summary;
use sheprd_chat_protocol::{Agent, naming};
use sheprd_client::one_shot;
use std::sync::atomic::AtomicBool;

pub(crate) fn run(agent: Agent, input: &str) -> Result<String, row_summary::Error> {
    let failed = |source| row_summary::Error::Naming {
        agent: agent.display_name(),
        source,
    };
    let prompt = format!("{}\n\n{input}", naming::TITLE_PROMPT);
    let answer = one_shot::ask_agent(agent, &prompt, &AtomicBool::new(false))
        .map_err(|failure| failed(failure.error))?;
    match naming::space_title_from(&answer) {
        naming::SpaceName::Name(title) => Ok(title),
        naming::SpaceName::NotEnoughContext | naming::SpaceName::Empty => {
            Err(failed(one_shot::Error::Empty))
        }
    }
}
