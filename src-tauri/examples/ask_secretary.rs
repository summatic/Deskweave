//! Asks the real, signed-in Claude Code what the app would ask it, without the app, its records or
//! Evoroute: a question, an instruction, and a lead's plan and report for it. Uses the account's
//! limit for about four calls.
//!
//! cargo run --example ask_secretary -- <personal|work>

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use std::{env, fs};

use deskweave_lib::call::Caller;
use deskweave_lib::lead::{Lead, Outcome};
use deskweave_lib::secretary::{reply, Known, Said};
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::workflows::Assistants;
use serde_json::json;

fn main() -> Result<(), String> {
    let space = env::args()
        .nth(1)
        .and_then(|label| Space::from_label(&label))
        .ok_or("usage: ask_secretary <personal|work>")?;
    let home = PathBuf::from(env::var_os("HOME").ok_or("HOME is not set")?);
    let own = SpaceDirs::new(&home, space);
    let other = SpaceDirs::new(&home, space.other());
    own.prepare(&other).map_err(|err| err.to_string())?;
    let caller = Caller::new(&home, space);
    let assistants = Assistants::default();
    let never = AtomicBool::new(false);

    // A small project of its own, deleted at the end.
    let project = own
        .root
        .join(format!("secretary-check-{}", std::process::id()));
    fs::create_dir(&project).map_err(|err| err.to_string())?;
    let result = (|| {
        fs::write(
            project.join("greet.py"),
            "def greet(name):\n    return 'Hello ' + nam\n",
        )
        .map_err(|err| err.to_string())?;
        let ask = |text: &str| {
            let started = Instant::now();
            let said = [Said {
                from: "user",
                text: text.into(),
            }];
            let projects = [project.clone()];
            let choice = &assistants.secretary;
            let answer = reply(
                &caller,
                &own,
                choice,
                &Known {
                    said: &said,
                    tasks: &[],
                    projects: &projects,
                    agents: &[],
                    sends: &[],
                },
                &never,
            )?;
            println!("\n[{:.1?}] {text}\n{answer:#?}", started.elapsed());
            Ok::<_, String>(answer)
        };
        if ask("이 앱에서 비서와 리드는 뭐가 달라?")?.task.is_some() {
            return Err("a question started a lead".to_string());
        }
        let instruction = "greet.py에 버그가 있어. 고치고 확인해 줘. 파일 이름은 바꾸지 마.";
        let handed = ask(instruction)?
            .task
            .ok_or("an instruction did not start a lead")?;
        let order = handed.order(instruction);
        let lead = Lead {
            caller: &caller,
            choice: &assistants.lead,
            order: &order,
            rounds: &[],
            folder: &project,
            stopped: &never,
        };
        let started = Instant::now();
        let plan = lead.plan()?;
        println!("\n[{:.1?}] plan\n{plan:#?}", started.elapsed());
        // As if the plan had run and its first node had failed.
        let outcomes = [Outcome {
            name: plan.nodes[0].name.clone(),
            status: "failed".into(),
            output: "파일을 쓸 수 없었습니다.".into(),
            checks: json!({}),
        }];
        let started = Instant::now();
        let report = lead.report(&outcomes, false)?;
        println!("\n[{:.1?}] report\n{report:#?}", started.elapsed());
        Ok(())
    })();
    fs::remove_dir_all(&project).map_err(|err| err.to_string())?;
    result
}
