//! How an agent that changes code is told to go about it, unless its bot tells it already.
//!
//! The app's own text follows the principles of pstack (https://github.com/cursor/plugins/tree/main/pstack,
//! MIT) in the app's words. Its skills cannot be used as they are: they start agents, choose models and
//! write outside the project, which the workflow and the user decide here.

use super::agent::{Level, Levels};

const EASY: &str = "\
- 시킨 일을 푸는 가장 작은 변경만 합니다. 상관없는 코드, 주석, 서식은 그대로 둡니다.
- 끝났다고 하기 전에 실제 결과로 확인합니다. 확인하지 못한 것은 최종 답에 적습니다.";

const MED: &str = "\
- 고치기 전에 관련 코드와 그것을 쓰는 곳을 읽고, 이미 있는 방식과 도구를 씁니다.
- 버그는 먼저 재현하고 원인이 생긴 곳에서 고칩니다. 증상을 숨기는 예외 처리나 재시도를 넣지 않습니다.
- 더하기 전에 뺄 것을 찾습니다. 한 번 쓰는 코드를 추상화하거나 나중을 위한 기능을 넣지 않습니다.
- 테스트는 쓰는 사람이 볼 수 있는 동작을 확인합니다. 그 동작이 깨지면 실패하고, 속만 바뀌면 그대로 통과해야 합니다.";

const HIGH: &str = "\
- 로직보다 데이터의 모양을 먼저 정합니다. 있을 수 없는 상태는 타입으로 막고, 바깥에서 온 값은 들어오는 곳에서 한 번만 검사합니다.
- 설계를 고르기 어려우면 방법을 두세 가지 떠올려 비교하고, 고른 까닭과 버린 방법을 최종 답에 짧게 적습니다.
- 일을 확인할 수 있는 작은 단위로 나누고, 하나가 통과한 뒤 다음으로 갑니다.
- 같은 가정으로 고친 것이 두 번 실패하면 더 고치지 말고 그 가정부터 확인합니다.
- 끝내기 전에 바꾼 것 전체를 처음 보는 사람처럼 다시 읽고, 줄일 수 있는 것을 줄입니다.";

/// What to tell the agent. `None` if the user has turned it off.
pub fn way(levels: &Levels, level: Level) -> Option<String> {
    match &levels.way {
        Some(own) => (!own.trim().is_empty()).then(|| own.trim().to_string()),
        None => Some(match level {
            Level::Easy => EASY.into(),
            Level::Med => format!("{MED}\n{EASY}"),
            Level::High => format!("{HIGH}\n{MED}\n{EASY}"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harder_work_gets_more_rules_and_the_users_own_come_first() {
        let mut levels = Levels::default();
        let of = |levels: &Levels| [Level::Easy, Level::Med, Level::High].map(|it| way(levels, it));
        let [easy, med, high] = of(&levels).map(Option::unwrap);
        assert!(med.contains(&easy) && high.contains(&med));
        levels.way = Some(" 테스트부터 씁니다.\n".into());
        assert!(of(&levels)
            .iter()
            .all(|way| way.as_deref() == Some("테스트부터 씁니다.")));
        levels.way = Some(" ".into());
        assert_eq!(of(&levels), [None, None, None]);
    }

    #[test]
    fn levels_saved_before_have_the_apps_way() {
        let levels: Levels =
            serde_json::from_str(r#"{"high":null,"med":null,"easy":null}"#).unwrap();
        assert_eq!(levels.way, None);
    }
}
