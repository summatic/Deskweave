//! What the user and the secretary say to each other, and what is kept in mind of it.

use std::sync::atomic::AtomicBool;
use std::thread;

use serde::Serialize;

use super::{lock, new_id, now, Desk, Secretary, TaskView};
use crate::contacts;
use crate::core::talk::{self, Attached, ChannelAnswer, From, Turn, TurnState};
use crate::core::task::{Task, TaskState};
use crate::kakao;
use crate::memory::{self, Context, Digest, Side, Topic};
use crate::records::Send;
use crate::secretary::{self, Arrived, Asked, Contacts, Said, Talk, Underway};
use crate::workflows::Choice;

/// Of a side chat, which is named after its first words.
const MOST_TITLE: usize = 40;

#[derive(Debug, Serialize)]
pub struct Chat {
    pub turns: Vec<Turn>,
    pub tasks: Vec<TaskView>,
    /// What was written to agents in channels.
    pub sends: Vec<Send>,
    /// What came back.
    pub answers: Vec<ChannelAnswer>,
    pub sides: Vec<Side>,
    pub topics: Vec<Topic>,
    pub secretary: Secretary,
}

/// What the secretary would get of a conversation now, for the user to look at.
#[derive(Debug, Serialize)]
pub struct Memory {
    pub digest: Option<Digest>,
    /// How many turns only the digest covers.
    pub summarised: usize,
    /// How many turns go along word for word, and the first of them.
    pub verbatim: usize,
    pub verbatim_from: Option<String>,
    /// How many of the older ones do not fit, which happens only while they cannot be summarised.
    pub left_out: usize,
    /// Why the last summary did not come about.
    pub problem: Option<String>,
}

impl Task {
    fn underway(&self) -> Underway {
        let report = self.pass().report.as_ref();
        let state = match (self.state, report) {
            (TaskState::Waiting, _) if self.pass().hold.is_some() => {
                "인수 대기: 사용량이 회복되면 이어서 합니다"
            }
            (TaskState::Waiting, _) => "대기",
            (TaskState::Running, _) => "실행",
            (TaskState::Feedback, None) => "피드백 대기: 실행 중인 노드가 사용자에게 물었습니다",
            (TaskState::Feedback, _) => "피드백 대기",
            (TaskState::Done, _) => "완료",
            (TaskState::Failed, _) => "실패",
        };
        Underway {
            title: self.order.title.clone(),
            state: state.to_string(),
            conclusion: report.map(|report| report.conclusion.clone()),
            question: report
                .and_then(|report| report.feedback.as_ref())
                .map(|feedback| feedback.question.clone()),
            error: self.error.clone(),
            order: (!self.is_over()).then(|| self.order.text()),
        }
    }
}

impl Desk {
    pub fn chat(&self) -> Result<Chat, String> {
        self.look();
        Ok(Chat {
            turns: self.0.records.turns()?,
            tasks: self.0.records.tasks()?.iter().map(Task::view).collect(),
            sends: self.0.records.sends()?,
            answers: self.0.records.answers()?,
            sides: self.0.records.sides()?,
            topics: self.0.records.topics()?,
            secretary: lock(&self.0.looked).secretary.clone(),
        })
    }

    /// Keeps what the user said and lets the secretary answer. The same `request` counts once.
    pub fn say(&self, request: &str, text: &str) -> Result<Turn, String> {
        self.say_in(None, request, text, Vec::new())
    }

    /// As `say`, in a side chat or with files.
    pub fn say_in(
        &self,
        side: Option<&str>,
        request: &str,
        text: &str,
        files: Vec<Attached>,
    ) -> Result<Turn, String> {
        let turn = said_by_user(request, text, files)?;
        let turn = Turn {
            side: side.map(str::to_string),
            ..turn
        };
        if let Some(side) = side {
            self.0.records.close_side(side, false)?;
        }
        let (turn, new) = self.0.records.say(request, turn)?;
        if new {
            self.talk();
        }
        Ok(turn)
    }

    /// Begins a side chat with its first words. It knows the main conversation up to now.
    pub fn begin_side(
        &self,
        request: &str,
        text: &str,
        files: Vec<Attached>,
    ) -> Result<Turn, String> {
        let turn = said_by_user(request, text, files)?;
        let name = match (text.trim(), turn.files.first()) {
            ("", Some(file)) => &file.name,
            _ => text,
        };
        let turns = self.0.records.turns()?;
        let main = memory::of_side(&turns, None);
        let side = Side {
            id: new_id('s')?,
            title: name.split_whitespace().collect::<Vec<_>>().join(" "),
            after: main.last().map(|turn| turn.id.clone()),
            at: now(),
            closed: false,
        };
        let side = Side {
            title: side.title.chars().take(MOST_TITLE).collect(),
            ..side
        };
        let turn = Turn {
            side: Some(side.id.clone()),
            ..turn
        };
        let (turn, new) = self.0.records.begin_side(&side, request, turn)?;
        if new {
            self.talk();
        }
        Ok(turn)
    }

    /// Its words stay. Saying something in it opens it again.
    pub fn close_side(&self, side: &str) -> Result<(), String> {
        self.0.records.close_side(side, true)?;
        self.announce();
        Ok(())
    }

    /// Puts a conclusion of a side chat into the main conversation, in the user's name.
    pub fn adopt(&self, side: &str, request: &str, text: &str) -> Result<Turn, String> {
        let turn = Turn {
            state: TurnState::Done,
            adopted: Some(side.to_string()),
            ..said_by_user(request, text, Vec::new())?
        };
        let (turn, _) = self.0.records.say(request, turn)?;
        self.announce();
        Ok(turn)
    }

    /// The talk so far no longer goes along. Decisions, open questions and tasks still do.
    pub fn begin_topic(&self) -> Result<(), String> {
        let turns = self.0.records.turns()?;
        let main = memory::of_side(&turns, None);
        if main.iter().any(|turn| turn.state == TurnState::Waiting) {
            return Err("비서가 답을 쓰고 있습니다. 답이 온 뒤에 눌러 주세요.".into());
        }
        let last = main.last().ok_or("아직 나눈 대화가 없습니다.")?;
        let topics = self.0.records.topics()?;
        if topics.iter().any(|topic| topic.after == last.id) {
            return Err("이미 새 주제입니다.".into());
        }
        self.0.records.begin_topic(&Topic {
            after: last.id.clone(),
            at: now(),
        })?;
        self.announce();
        self.tidy_later(None);
        Ok(())
    }

    pub fn memory(&self, side: Option<&str>) -> Result<Memory, String> {
        let (turns, digests) = (self.0.records.turns()?, self.0.records.digests()?);
        let all = memory::of_side(&turns, side);
        let whole = all.len();
        let context = memory::context(all, &digests, side, None);
        let left_out = secretary::left_out(&said(&context, &self.0.records.sides()?));
        Ok(Memory {
            digest: context.digest.cloned(),
            summarised: whole - context.turns.len(),
            verbatim: context.turns.len() - left_out,
            verbatim_from: context.turns.get(left_out).map(|turn| turn.id.clone()),
            left_out,
            problem: lock(&self.0.untidy).get(&side.map(str::to_string)).cloned(),
        })
    }

    /// Takes one note out of what the secretary keeps in mind. What was said stays.
    pub fn forget(&self, side: Option<&str>, note: &str) -> Result<(), String> {
        let _tidying = lock(&self.0.tidying);
        let digests = self.0.records.digests()?;
        let of_side = |digest: &&Digest| digest.side.as_deref() == side;
        let latest = digests.iter().rev().find(of_side);
        let latest = latest.ok_or("정리한 기억이 없습니다.")?;
        let next = memory::without(latest, note, new_id('d')?, now())?;
        self.0.records.add_digest(&next)?;
        self.announce();
        Ok(())
    }

    fn tidy_later(&self, side: Option<String>) {
        let desk = self.clone();
        thread::spawn(move || desk.tidy(side.as_deref(), false));
    }

    /// Summarises what is due. If that fails, the turns go along as they are and the next call
    /// tries again.
    fn tidy(&self, side: Option<&str>, only_topics: bool) {
        let _tidying = lock(&self.0.tidying);
        let key = side.map(str::to_string);
        loop {
            match self.tidy_once(side, only_topics) {
                Ok(true) => self.announce(),
                Ok(false) => {
                    if !only_topics {
                        lock(&self.0.untidy).remove(&key);
                    }
                    return;
                }
                Err(problem) => {
                    lock(&self.0.untidy).insert(key, problem);
                    return;
                }
            }
        }
    }

    /// Returns whether there was something to do.
    fn tidy_once(&self, side: Option<&str>, only_topics: bool) -> Result<bool, String> {
        let records = &self.0.records;
        let (turns, digests) = (records.turns()?, records.digests()?);
        let topics = match side {
            None => records.topics()?,
            Some(_) => Vec::new(),
        };
        let context = memory::context(memory::of_side(&turns, side), &digests, side, None);
        if only_topics && !context.has_topic(&topics) {
            return Ok(false);
        }
        let Some(due) = memory::due(&context, &topics) else {
            return Ok(false);
        };
        let digest = memory::digest(
            &*self.0.assistant,
            &self.secretary_now()?,
            &self.dirs().root,
            &context,
            &due,
            || new_id('d'),
            now,
        )?;
        records.add_digest(&digest)?;
        Ok(true)
    }

    pub fn say_again(&self, turn: &str) -> Result<(), String> {
        let turns = self.0.records.turns()?;
        let failed = turns
            .iter()
            .any(|known| known.id == turn && known.state == TurnState::Failed);
        if !failed {
            return Err("다시 시도할 수 없는 말입니다.".into());
        }
        self.0.records.set_turn(turn, TurnState::Waiting, None)?;
        self.talk();
        Ok(())
    }

    fn talk(&self) {
        self.announce();
        let desk = self.clone();
        thread::spawn(move || {
            let _talking = lock(&desk.0.talking);
            // The records fail only if the disk does, and the page then shows that by itself.
            while let Ok(true) = desk.answer_next().and_then(|any| match any {
                true => Ok(true),
                false => desk.report_next(),
            }) {
                desk.announce();
            }
        });
    }

    /// Keeps what an agent in a channel answered, and lets the secretary tell the user of it.
    pub fn hear(&self, send: &str, ts: &str, text: &str) -> Result<(), String> {
        self.0.records.add_answer(&ChannelAnswer {
            id: new_id('a')?,
            send: send.to_string(),
            ts: ts.to_string(),
            text: text.to_string(),
            at: now(),
            state: TurnState::Waiting,
            error: None,
            report: None,
            by: None,
        })?;
        self.talk();
        Ok(())
    }

    /// Lets the secretary read an answer once more after it failed to.
    pub fn hear_again(&self, answer: &str) -> Result<(), String> {
        let answers = self.0.records.answers()?;
        let failed = |known: &ChannelAnswer| known.id == answer && known.state == TurnState::Failed;
        if !answers.iter().any(failed) {
            return Err("다시 읽을 수 없는 답입니다.".into());
        }
        let waiting = TurnState::Waiting;
        self.0.records.set_answer(answer, waiting, None)?;
        self.talk();
        Ok(())
    }

    /// Returns whether an answer from a channel waited. What it says may be somebody else's idea, so
    /// it starts no task, and what the secretary writes back waits for the user.
    fn report_next(&self) -> Result<bool, String> {
        let records = &self.0.records;
        let answers = records.answers()?;
        let waiting = |answer: &&ChannelAnswer| answer.state == TurnState::Waiting;
        let Some(next) = answers.iter().find(waiting) else {
            return Ok(false);
        };
        let (mut turns, sends) = (records.turns()?, records.sends()?);
        turns.retain(|turn| turn.state != TurnState::Waiting);
        let send = sends.iter().find(|send| send.id == next.send);
        let origin = send.and_then(|send| talk::origin(&sends, send));
        let turn = turns.iter().find(|turn| Some(turn.id.as_str()) == origin);
        let (Some(send), Some(turn)) = (send, turn) else {
            let lost = "이 답이 어느 대화의 것인지 찾지 못했습니다.";
            records.set_answer(&next.id, TurnState::Failed, Some(lost))?;
            return Ok(true);
        };
        let contacts = contacts::load(&self.dirs().settings);
        let arrived = Arrived {
            name: send.agent_name.clone(),
            to: send.text.clone(),
            text: next.text.clone(),
        };
        let side = turn.side.as_deref();
        match self.respond(&turns, side, &contacts, Vec::new(), Some(arrived)) {
            Ok((mut answer, by)) => {
                answer.leave_it_to_the_user();
                let mut sends = Vec::new();
                for message in answer.messages {
                    let send = message.send(new_id('s')?, &contacts, turn, "", true);
                    sends.extend(send.map(|send| Send { at: now(), ..send }));
                }
                records.report(&next.id, &answer.reply, &by, &sends)?;
            }
            Err(error) => {
                lock(&self.0.looked).at = None;
                records.set_answer(&next.id, TurnState::Failed, Some(&error))?;
            }
        }
        Ok(true)
    }

    /// Returns whether something waited for an answer.
    fn answer_next(&self) -> Result<bool, String> {
        let records = &self.0.records;
        let mut turns = records.turns()?;
        let waiting = |turn: &Turn| turn.state == TurnState::Waiting;
        let Some(next) = turns.iter().position(waiting) else {
            return Ok(false);
        };
        // It comes last, also when other things were said since it first failed.
        let next = turns.remove(next);
        turns.retain(|turn| !waiting(turn));
        turns.push(next);
        let next = turns.last().expect("just added");
        // Fixed for the whole answer, so that it cannot name anybody who was not on its list.
        let contacts = contacts::load(&self.dirs().settings);
        let heard = match contacts.asks_about_rooms(&next.text) {
            true => self.0.records.heard(&contacts.rooms(), &next.text)?,
            false => Vec::new(),
        };
        let heard_any = !heard.is_empty();
        let attached = attached(&turns);
        // A new topic began, and the talk before it has not been put away yet.
        if next.side.is_none() {
            self.tidy(None, true);
        }
        match self.answer(&turns, &contacts, heard) {
            Ok((mut answer, by)) => {
                if heard_any {
                    answer.leave_it_to_the_user();
                }
                let task = match answer.task {
                    Some(handed) => Some(Task::new(
                        new_id('t')?,
                        handed.order(&next.text, &next.files, &attached),
                        now(),
                    )),
                    None => None,
                };
                let reply = Turn {
                    id: new_id('c')?,
                    from: From::Secretary,
                    text: answer.reply,
                    at: now(),
                    state: TurnState::Done,
                    error: None,
                    task: task.as_ref().map(|task| task.id.clone()),
                    by: Some(by),
                    side: next.side.clone(),
                    adopted: None,
                    files: vec![],
                };
                let mut sends = Vec::new();
                for message in answer.messages {
                    sends.extend(message.send(
                        new_id('s')?,
                        &contacts,
                        &reply,
                        &next.text,
                        heard_any,
                    ));
                }
                records.reply(&next.id, &reply, task.as_ref(), &sends)?;
                if let Some(task) = task {
                    self.start(&task.id);
                }
                self.tidy_later(next.side.clone());
            }
            Err(error) => {
                lock(&self.0.looked).at = None;
                records.set_turn(&next.id, TurnState::Failed, Some(&error))?;
            }
        }
        Ok(true)
    }

    /// Answers the last of `turns`, and says who did.
    pub(super) fn answer(
        &self,
        turns: &[Turn],
        contacts: &Contacts,
        rooms: Vec<kakao::Heard>,
    ) -> Result<(secretary::Reply, Choice), String> {
        let next = turns.last().ok_or("답할 말이 없습니다.")?;
        self.respond(turns, next.side.as_deref(), contacts, rooms, None)
    }

    /// Answers the last of `turns`, or tells what `arrived` for the conversation `side`.
    fn respond(
        &self,
        turns: &[Turn],
        side: Option<&str>,
        contacts: &Contacts,
        rooms: Vec<kakao::Heard>,
        arrived: Option<Arrived>,
    ) -> Result<(secretary::Reply, Choice), String> {
        let (digests, sides) = (self.0.records.digests()?, self.0.records.sides()?);
        let mut own = memory::context(memory::of_side(turns, side), &digests, side, None);
        // It may have failed before the digest that covers it, and is asked again now.
        if let (None, Some(next)) = (&arrived, turns.last()) {
            if own.turns.last().is_none_or(|last| last.id != next.id) {
                own.turns.push(next);
            }
        }
        let talk = |context: &Context| Talk {
            digest: context.digest.cloned(),
            said: said(context, &sides),
        };
        let begun = sides.iter().find(|known| Some(known.id.as_str()) == side);
        // A side chat without `after` began before anything was said in the main conversation.
        let main = begun.and_then(|side| side.after.as_deref()).map(|after| {
            let main = memory::of_side(turns, None);
            talk(&memory::context(main, &digests, None, Some(after)))
        });
        let tasks = self.0.records.tasks()?;
        let asked = Asked {
            talk: talk(&own),
            main,
            tasks: tasks.iter().map(Task::underway).collect(),
            projects: self.projects().list(),
            bots: self.workflows()?.bots_at_work()?,
            agents: contacts.reachable(),
            rooms,
            sends: secretary::written(&self.0.records.sends()?, &self.0.records.answers()?),
            attached: attached(turns),
            arrived,
        };
        self.as_secretary(|choice| {
            let never = AtomicBool::new(false);
            let answer = secretary::reply(
                &*self.0.assistant,
                &self.dirs().root,
                choice,
                &asked,
                &never,
            )?;
            Ok((answer, choice.clone()))
        })
    }
}

fn said_by_user(request: &str, text: &str, files: Vec<Attached>) -> Result<Turn, String> {
    if text.trim().is_empty() && files.is_empty() {
        return Err("보낼 내용이 없습니다.".into());
    }
    if request.is_empty() {
        return Err("요청 ID가 없습니다.".into());
    }
    Ok(Turn {
        id: new_id('c')?,
        from: From::User,
        text: text.to_string(),
        at: now(),
        state: TurnState::Waiting,
        error: None,
        task: None,
        side: None,
        adopted: None,
        files,
        by: None,
    })
}

fn attached(turns: &[Turn]) -> Vec<Attached> {
    turns.iter().flat_map(|turn| turn.files.clone()).collect()
}

pub(super) fn said(context: &Context, sides: &[Side]) -> Vec<Said> {
    let title = |id: &String| sides.iter().find(|side| side.id == *id);
    let turns = context.turns.iter();
    turns
        .map(|turn| Said {
            from: match turn.from {
                From::User => "user",
                From::Secretary => "secretary",
            },
            text: turn.text.clone(),
            files: turn.files.clone(),
            adopted_from: turn
                .adopted
                .as_ref()
                .and_then(title)
                .map(|side| side.title.clone()),
        })
        .collect()
}
