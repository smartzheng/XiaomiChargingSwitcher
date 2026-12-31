#![windows_subsystem = "windows"]
mod charging;
mod draw;
mod menu_motion;
mod native;
mod ui;

use charging::Action;
use std::process::ExitCode;

#[derive(PartialEq, Eq, Debug)]
enum Launch {
    Tray,
    Show,
    Status,
    Apply(Action),
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Launch, String> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Launch::Tray);
    };
    if args.next().is_some() {
        return Err("一次只接受一个命令行参数。".into());
    }
    match first.to_ascii_lowercase().as_str() {
        "--show" => Ok(Launch::Show),
        "--status" => Ok(Launch::Status),
        "--toggle" => Ok(Launch::Apply(Action::Toggle)),
        "--set80" | "--protect" => Ok(Launch::Apply(Action::Protect)),
        "--set100" | "--full" => Ok(Launch::Apply(Action::Full)),
        _ => Err(format!("无法识别参数 {first}")),
    }
}

fn main() -> ExitCode {
    if std::env::args_os().len() == 2 {
        match std::env::args_os().nth(1).unwrap().to_str() {
            Some("--worker-protect") => return ExitCode::from(charging::worker(true)),
            Some("--worker-full") => return ExitCode::from(charging::worker(false)),
            _ => {}
        }
    }
    let result = parse(std::env::args().skip(1)).and_then(|launch| match launch {
        Launch::Status => {
            let state = charging::status();
            println!(
                "protected={:?} threshold={:?} limit={:?}",
                state.protected,
                state.threshold,
                state.limit()
            );
            if state.protected.is_some() {
                Ok(())
            } else {
                Err("未检测到小米充电保护配置。".into())
            }
        }
        Launch::Apply(action) if !cfg!(feature = "preview") => charging::apply(action)
            .map(|()| native::refresh_instance())
            .map_err(|e| e.to_string()),
        Launch::Apply(_) => Err("预览模式不能修改充电设置。".into()),
        Launch::Tray | Launch::Show => {
            native::run(launch == Launch::Show).map_err(|e| e.to_string())
        }
    });
    if let Err(error) = result {
        native::warning(&error);
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_launchers() {
        assert_eq!(
            parse(["--SET80".into()]),
            Ok(Launch::Apply(Action::Protect))
        );
        assert_eq!(parse(["--set100".into()]), Ok(Launch::Apply(Action::Full)));
        assert_eq!(
            parse(["--toggle".into()]),
            Ok(Launch::Apply(Action::Toggle))
        );
        assert_eq!(parse([]), Ok(Launch::Tray));
        assert!(parse(["--set80".into(), "--set100".into()]).is_err());
    }
}
