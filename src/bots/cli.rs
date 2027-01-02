//! All CLI paths submit the same typed changes as the desktop.
use super::{Change, Desk, Record, schedule};
use crate::jobs;
use anyhow::{Context, Result, bail, ensure};
use rusqlite::OptionalExtension;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

fn json(value: impl Serialize) -> Result<String> {
    Ok(serde_json::to_string_pretty(&value)?)
}

struct Options<'a>(BTreeMap<&'a str, &'a str>);
impl<'a> Options<'a> {
    fn parse(args: &'a [String], allowed: &[&str]) -> Result<Self> {
        let mut map = BTreeMap::new();
        for pair in args.chunks(2) {
            ensure!(
                pair.len() == 2 && allowed.contains(&pair[0].as_str()),
                "参数无效或缺少值，请查看 docs/bots.md"
            );
            ensure!(
                map.insert(pair[0].as_str(), pair[1].as_str()).is_none(),
                "请勿重复指定同一选项"
            );
        }
        Ok(Self(map))
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).copied()
    }
    fn need(&self, name: &str) -> Result<&str> {
        self.get(name)
            .filter(|v| !v.is_empty())
            .with_context(|| format!("请提供 {name}"))
    }
    fn id(&self) -> Result<i64> {
        self.need("--id")?
            .trim_start_matches('#')
            .parse()
            .context("请提供有效的 --id")
    }
}

impl Desk {
    fn cli_bot(&self, key: &str) -> Result<i64> {
        let numeric = key.trim_start_matches('#').parse::<i64>().ok();
        self.bots()?
            .into_iter()
            .find(|b| {
                Some(b.id) == numeric
                    || (numeric.is_none()
                        && b.name.eq_ignore_ascii_case(key.trim_start_matches('@')))
            })
            .map(|b| b.id)
            .context("未找到助手，请使用 stars bot list 查看编号")
    }
    pub(super) fn cli(&self, c: &jobs::Cli) -> Result<String> {
        let args = &c.args;
        let domain = args.first().map(String::as_str);
        let action = args.get(1).map_or("list", String::as_str);
        let rest = args.get(2..).unwrap_or_default();
        match domain {
            Some("schedule") => self.schedule_cli(action, rest, &c.cwd),
            Some("bot") => match action {
                "list" => json(self.bots()?),
                "inbox" | "needs" => json(
                    self.jobs()?
                        .into_iter()
                        .filter(Record::waiting)
                        .collect::<Vec<_>>(),
                ),
                "history" | "jobs" => json(self.jobs()?),
                "create" | "add" => {
                    let opts = Options::parse(rest, &["--name", "--host", "--agent", "--profile"])?;
                    let host = opts.get("--host").map(str::parse).transpose()?;
                    let profile = match opts.get("--profile") {
                        Some(value) => value.parse().context("请使用数字账号 ID")?,
                        None => self.db.query_row(
                            "SELECT cast(value AS INTEGER) FROM preferences WHERE key='profile'",
                            [],
                            |r| r.get(0),
                        ).optional()?.unwrap_or_default(),
                    };
                    self.change(Change::Create {
                        name: opts.need("--name")?.into(),
                        avatar: Default::default(),
                        host,
                        agent: opts.need("--agent")?.into(),
                        profile,
                        template: String::new(),
                        goal: String::new(),
                        soul: None,
                    })
                }
                "run" => {
                    let opts = Options::parse(rest, &["--bot", "--prompt"])?;
                    self.change(Change::Run(
                        self.cli_bot(opts.need("--bot")?)?,
                        opts.need("--prompt")?.into(),
                        c.cwd.canonicalize()?,
                    ))
                }
                "pause" | "resume" | "archive" => {
                    let opts = Options::parse(rest, &["--bot"])?;
                    let bot = self.cli_bot(opts.need("--bot")?)?;
                    self.change(if action == "archive" {
                        Change::Archive(bot)
                    } else {
                        Change::Toggle(bot, action == "resume")
                    })
                }
                "reply" => {
                    let opts = Options::parse(rest, &["--id", "--text"])?;
                    self.reply(opts.id()?, opts.need("--text")?)
                }
                "cancel" | "retry" | "prioritize" | "assign" => {
                    let opts = Options::parse(rest, &["--id", "--bot"])?;
                    let id = opts.id()?;
                    self.change(match action {
                        "cancel" => Change::Cancel(id),
                        "retry" => Change::Retry(id),
                        "prioritize" => Change::Prioritize(id),
                        _ => Change::Assign(id, self.cli_bot(opts.need("--bot")?)?),
                    })
                }
                "configure" => {
                    let opts = Options::parse(rest, &["--bot", "--host", "--agent", "--profile"])?;
                    self.change(Change::Configure {
                        bot: self.cli_bot(opts.need("--bot")?)?,
                        agent: opts.need("--agent")?.into(),
                        profile: opts.need("--profile")?.parse()?,
                        host: opts.get("--host").map(str::parse).transpose()?,
                    })
                }
                "crew" => self.crew_cli(rest, &c.cwd),
                _ => {
                    bail!("stars bot list|create|run|pause|resume|archive|needs|reply|history|crew")
                }
            },
            _ => bail!("未知自动化命令"),
        }
    }
    fn crew_cli(&self, args: &[String], cwd: &Path) -> Result<String> {
        let action = args.first().map_or("list", String::as_str);
        let rest = args.get(1..).unwrap_or_default();
        match action {
            "list" => json(self.crews()?),
            "history" => json(self.batches()?),
            "create" | "add" => {
                let opts = Options::parse(rest, &["--name", "--members"])?;
                let members = opts
                    .need("--members")?
                    .split(',')
                    .map(|s| self.cli_bot(s.trim()))
                    .collect::<Result<Vec<_>>>()?;
                self.add_crew(opts.need("--name")?, members)
            }
            "send" | "run" => {
                let opts = Options::parse(rest, &["--id", "--prompt"])?;
                self.change(Change::Group(
                    opts.id()?,
                    opts.need("--prompt")?.into(),
                    cwd.canonicalize()?,
                ))
            }
            "disband" => {
                let opts = Options::parse(rest, &["--id"])?;
                self.change(Change::Disband(opts.id()?))
            }
            _ => bail!("stars bot crew list|create|send|history|disband"),
        }
    }
    fn schedule_cli(&self, action: &str, args: &[String], cwd: &Path) -> Result<String> {
        match action {
            "list" => json(self.plans()?),
            "add" => {
                let opts = Options::parse(
                    args,
                    &[
                        "--bot", "--prompt", "--cron", "--rrule", "--preset", "--event", "--match",
                    ],
                )?;
                let rules: Vec<_> = ["--cron", "--rrule", "--preset", "--event"]
                    .iter()
                    .filter_map(|flag| opts.get(flag).map(|v| (*flag, v)))
                    .collect();
                ensure!(
                    rules.len() == 1,
                    "请选择 --cron、--rrule、--preset、--event 之一"
                );
                let rule = match rules[0] {
                    ("--event", kind) => format!("event:{kind}"),
                    ("--rrule", value) => format!("RRULE:{}", value.trim_start_matches("RRULE:")),
                    ("--cron", expr) => {
                        ensure!(expr.split_whitespace().count() == 5, "请使用五段 Cron");
                        expr.to_owned()
                    }
                    (_, preset) => {
                        ensure!(
                            schedule::PRESETS.iter().any(|(key, _, _)| *key == preset),
                            "预设支持 hourly、daily、weekdays、weekly"
                        );
                        preset.to_owned()
                    }
                };
                self.add_plan(
                    self.cli_bot(opts.need("--bot")?)?,
                    &rule,
                    opts.need("--prompt")?,
                    opts.get("--match").unwrap_or_default(),
                    &cwd.canonicalize()?,
                )
            }
            "pause" | "resume" | "remove" | "run" => {
                let opts = Options::parse(args, &["--id"])?;
                let id = opts.id()?;
                self.change(match action {
                    "remove" => Change::Remove(id),
                    "run" => Change::Fire(id),
                    _ => Change::Enable(id, action == "resume"),
                })
            }
            _ => bail!("stars schedule list|add|pause|resume|run|remove"),
        }
    }
}
