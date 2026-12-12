//! The screens of the code section: the code home, the problem screen with its clock and verdict panel, and the code part of the profile.
//! Each `*_page` loads its data from the server and hands it to the screen that renders it.
//!
//! A run starts at the first edit or the first submission, whichever comes first, and ends at the first accepted submission; a failed submission leaves the clock running.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::future::Future;
use core::time::Duration;

use api::{
    CodeDomainId, CodeDomainSummary, CodeProfile, Difficulty, JudgeStatus, ProblemId, ProblemView,
    Submission, SubmissionResult, Verdict,
};
use corpus::Lang;
use leptos::either::{Either, EitherOf3, EitherOf8};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsValue;
use leptos::web_sys::js_sys;

use super::data::{Attempt, localized};
use super::editor::editor;
use super::endpoints;
use super::format::{call, count, solve_time};
use super::highlight;
use crate::app::{Ctx, Screen};
use crate::client::{self, Failure};
use crate::i18n::{Msg, text};
use crate::{figures, i18n};

fn now_ms() -> f64 {
    window().performance().map_or(0.0, |p| p.now())
}

fn ms_since(start: f64) -> u64 {
    let ms = now_ms() - start;
    if ms.is_finite() && ms > 0.0 {
        ms as u64
    } else {
        0
    }
}

fn failure_text(lang: Lang, failure: Failure) -> &'static str {
    match failure {
        Failure::Api(code) => i18n::error_text(lang, code),
        Failure::Network => text(lang, Msg::ErrNetwork),
        Failure::Unexpected => text(lang, Msg::ErrUnexpected),
    }
}

/// `●●○` for difficulty 2, with the number for a screen reader.
fn difficulty(lang: Signal<Lang>, level: Difficulty) -> impl IntoView {
    let n = level.get();
    let dots: String = (1..=3).map(|i| if i <= n { '●' } else { '○' }).collect();
    view! {
        <span class="difficulty" role="img" aria-label=move || format!("{} {n}", text(lang.get(), Msg::CodeDifficulty))>
            {dots}
        </span>
    }
}

/// Task text with every `backtick` span as inline code.
fn task_text(source: &str) -> impl IntoView + use<> {
    source
        .split('`')
        .enumerate()
        .map(|(i, part)| {
            let part = String::from(part);
            if i % 2 == 1 {
                Either::Left(view! { <code>{part}</code> })
            } else {
                Either::Right(part)
            }
        })
        .collect_view()
}

fn highlighted(source: &str) -> String {
    let mut spans = Vec::new();
    let mut html = String::new();
    highlight::tokenize(source, highlight::LineState::Code, &mut spans);
    highlight::push_html(source, &spans, &mut html);
    html
}

fn progress_bar(solved: usize, total: usize) -> impl IntoView {
    let percent = (solved * 100).checked_div(total).unwrap_or(0);
    view! {
        <span class="bar" role="presentation"><span class="bar-fill" style=format!("width: {percent}%")></span></span>
    }
}

pub(crate) fn home(
    lang: Signal<Lang>,
    domains: Vec<CodeDomainSummary>,
    judge: Signal<JudgeStatus>,
    open: Callback<(CodeDomainId, ProblemId)>,
) -> impl IntoView {
    let message = move |msg| text(lang.get(), msg);
    let sections = domains
        .into_iter()
        .map(|CodeDomainSummary { domain, problems }| {
            let solved = problems.iter().filter(|p| p.best.is_some()).count();
            let total = problems.len();
            let name = domain.name;
            let rows = problems
                .into_iter()
                .map(|problem| {
                    let id = (domain.id.clone(), problem.id.clone());
                    let title = problem.title.clone();
                    let target = problem.target_instructions;
                    let best = problem.best;
                    view! {
                        <li class="problem-row">
                            <button class="problem-open" on:click=move |_| open.run(id.clone())>
                                <span class="problem-title">{move || String::from(localized(&title, lang.get()))}</span>
                                {difficulty(lang, problem.difficulty)}
                                <span class="problem-best">
                                    {move || match best {
                                        Some(best) => Either::Left(view! {
                                            <span class="best-time" title=move || message(Msg::CodeBestTime)>{solve_time(best.time_ms, lang.get())}</span>
                                            <span class=if best.instructions <= target { "best-instr efficient" } else { "best-instr" } title=move || message(Msg::CodeFewestInstructions)>
                                                {count(best.instructions, lang.get())}" "{message(Msg::CodeInstructions)}
                                            </span>
                                        }),
                                        None => Either::Right(view! { <span class="muted">{message(Msg::CodeNotSolved)}</span> }),
                                    }}
                                </span>
                            </button>
                        </li>
                    }
                })
                .collect_view();
            view! {
                <section class="code-domain">
                    <header class="code-domain-head">
                        <h2>{move || String::from(localized(&name, lang.get()))}</h2>
                        <span class="code-progress">
                            {progress_bar(solved, total)}
                            <span>{move || format!("{solved} / {total} {}", message(Msg::CodeSolved))}</span>
                        </span>
                    </header>
                    <ul class="problems">{rows}</ul>
                </section>
            }
        })
        .collect_view();
    view! {
        <main class="page code-home">
            <h1>{move || message(Msg::Code)}</h1>
            {move || (judge.get() == JudgeStatus::Unavailable).then(|| view! {
                <p class="notice judge-down" role="status">{message(Msg::CodeJudgeUnavailable)}</p>
            })}
            <div class="code-domains">{sections}</div>
        </main>
    }
}

/// What the verdict panel shows.
#[derive(Debug, Clone, PartialEq)]
enum Panel {
    Empty,
    Checking,
    Answer(SubmissionResult),
    Failed(Failure),
}

pub(crate) fn problem_screen<S, Fut>(
    lang: Signal<Lang>,
    problem: ProblemView,
    judge: Signal<JudgeStatus>,
    submit: S,
    back: Callback<()>,
) -> impl IntoView
where
    S: Fn(Attempt) -> Fut + Copy + Send + Sync + 'static,
    Fut: Future<Output = client::Result<SubmissionResult>> + 'static,
{
    let message = move |msg| text(lang.get(), msg);
    let run = RwSignal::new(0_u32);
    let started = RwSignal::new(None::<f64>);
    let elapsed = RwSignal::new(0_u64);
    let ticker = StoredValue::new(None::<IntervalHandle>);
    let submissions = StoredValue::new(0_u32);
    let panel = RwSignal::new(Panel::Empty);
    let solved = RwSignal::new(None::<api::CodeSolve>);
    let source = StoredValue::new(None::<StoredValue<String>>);
    let label = Signal::derive(move || text(lang.get(), Msg::Code));
    let ProblemView {
        domain,
        id,
        title,
        task,
        difficulty: level,
        function,
        params,
        starter,
        target_instructions: target,
        tests: _,
    } = problem;

    let stop_clock = move || {
        if let Some(handle) = ticker.try_get_value().flatten() {
            handle.clear();
            ticker.set_value(None);
        }
    };
    on_cleanup(stop_clock);
    let start_clock = move || {
        if started.get_untracked().is_some() || solved.get_untracked().is_some() {
            return;
        }
        let start = now_ms();
        started.set(Some(start));
        let tick = move || {
            _ = elapsed.try_set(ms_since(start));
        };
        ticker.set_value(set_interval_with_handle(tick, Duration::from_millis(200)).ok());
    };
    let new_run = move || {
        stop_clock();
        started.set(None);
        elapsed.set(0);
        submissions.set_value(0);
        panel.set(Panel::Empty);
        solved.set(None);
        run.update(|n| *n += 1);
    };

    let log_id = StoredValue::new(format!("{domain}/{id}"));
    let send = move || {
        let busy = matches!(panel.get_untracked(), Panel::Checking);
        if busy
            || solved.get_untracked().is_some()
            || judge.get_untracked() == JudgeStatus::Unavailable
        {
            return;
        }
        let Some(code) = source.get_value().map(|s| s.get_value()) else {
            return;
        };
        start_clock();
        let elapsed_ms = started.get_untracked().map_or(0, ms_since);
        let first_submission = submissions.get_value() == 0;
        submissions.update_value(|n| *n += 1);
        panel.set(Panel::Checking);
        let log_id = log_id.get_value();
        spawn_local(async move {
            let answer = submit(Attempt {
                code,
                elapsed_ms,
                first_submission,
            })
            .await;
            // Why: the player can leave the problem screen while the judge runs.
            if panel.is_disposed() {
                return;
            }
            match answer {
                Ok(result) => {
                    leptos::logging::log!(
                        "code submission problem={log_id} elapsed_ms={elapsed_ms} first={first_submission} verdict={:?}",
                        result.verdict
                    );
                    if let Some(solve) = result.solved {
                        stop_clock();
                        elapsed.set(solve.elapsed_ms);
                        solved.set(Some(solve));
                    }
                    panel.set(Panel::Answer(result));
                }
                Err(failure) => {
                    leptos::logging::warn!(
                        "code submission failed problem={log_id} failure={failure:?}"
                    );
                    panel.set(Panel::Failed(failure));
                }
            }
        });
    };
    let on_edit = Callback::new(move |()| start_clock());
    let on_submit = Callback::new(move |()| send());

    let signature = highlighted(&format!("def {function}({}):", params.join(", ")));
    let editor_view = move || {
        run.track();
        let starter = starter.clone();
        untrack(move || {
            let (view, handle) = editor(&starter, label, on_edit, on_submit);
            source.set_value(Some(handle));
            view
        })
    };
    let clock = move || {
        let shown = figures::clock(Duration::from_millis(elapsed.get()));
        let class = match (started.get().is_some(), solved.get().is_some()) {
            (_, true) => "clock solved",
            (true, false) => "clock running",
            (false, false) => "clock",
        };
        view! { <span class=class>{shown}</span> }
    };
    let can_submit = move || {
        judge.get() == JudgeStatus::Ready
            && solved.get().is_none()
            && !matches!(panel.get(), Panel::Checking)
    };
    let function_name = function.clone();
    let panel_view = move || match panel.get() {
        Panel::Empty => EitherOf3::A(
            view! { <p class="muted verdict-hint">{message(Msg::CodeClockStarts)}</p> },
        ),
        Panel::Checking => EitherOf3::B(
            view! { <p class="verdict checking" role="status">{message(Msg::CodeChecking)}</p> },
        ),
        Panel::Answer(result) => EitherOf3::C(Either::Left(verdict_panel(
            lang,
            &function_name,
            target,
            result,
        ))),
        Panel::Failed(failure) => EitherOf3::C(Either::Right(view! {
            <div class="verdict bad" role="status"><p class="error">{failure_text(lang.get(), failure)}</p></div>
        })),
    };

    view! {
        <main class="page code-problem">
            <button class="back" on:click=move |_| back.run(())>"← "{move || message(Msg::CodeAllProblems)}</button>
            <header class="problem-head">
                <h1>{move || String::from(localized(&title, lang.get()))}</h1>
                {difficulty(lang, level)}
            </header>
            <p class="task">{move || task_text(localized(&task, lang.get()))}</p>
            <p class="signature">
                <span class="muted">{move || message(Msg::CodeSignature)}": "</span>
                <code class="signature-code" inner_html=signature></code>
            </p>
            {move || (judge.get() == JudgeStatus::Unavailable).then(|| view! {
                <p class="notice judge-down" role="status">{message(Msg::CodeJudgeUnavailable)}</p>
            })}
            <div class="workbench">
                <div class="editor-column">
                    {editor_view}
                    <div class="editor-bar">
                        {clock}
                        <span class="muted key-hint">{move || message(Msg::CodeSubmitKey)}</span>
                        {move || match solved.get() {
                            None => Either::Left(view! {
                                <button class="button primary" disabled=move || !can_submit() on:click=move |_| send()>
                                    {move || message(Msg::CodeSubmit)}
                                </button>
                            }),
                            Some(_) => Either::Right(view! {
                                <button class="button" on:click=move |_| new_run()>{move || message(Msg::CodeAgain)}</button>
                            }),
                        }}
                    </div>
                </div>
                <aside class="verdict-column" aria-live="polite">{panel_view}</aside>
            </div>
        </main>
    }
}

fn verdict_panel(
    lang: Signal<Lang>,
    function: &str,
    target: u64,
    result: SubmissionResult,
) -> impl IntoView + use<> {
    let message = move |msg| text(lang.get(), msg);
    let SubmissionResult {
        verdict,
        failing,
        solved,
        earned,
    } = result;
    let failing_call = failing.as_ref().map(|f| call(function, &f.args));
    let expected = failing.as_ref().map(|f| {
        let mut out = String::new();
        super::format::repr(&f.expected, &mut out);
        out
    });
    let keep_going = move || view! { <p class="muted">{message(Msg::CodeClockRuns)}</p> };
    match verdict {
        Verdict::Accepted { instructions } => {
            let time = solved.map(|s| s.elapsed_ms);
            let previous = solved.and_then(|s| s.previous).map(|best| {
                view! {
                    <p class="muted previous">
                        {move || format!(
                            "{}: {} · {} {}",
                            message(Msg::CodePreviousBest),
                            solve_time(best.time_ms, lang.get()),
                            count(best.instructions, lang.get()),
                            message(Msg::CodeInstructions),
                        )}
                    </p>
                }
            });
            let within = instructions <= target;
            let earned = (!earned.is_empty()).then(|| {
                let items = earned
                    .into_iter()
                    .map(|achievement| {
                        let title = achievement.title;
                        view! { <li>{move || String::from(localized(&title, lang.get()))}</li> }
                    })
                    .collect_view();
                view! {
                    <h3>{move || message(Msg::CodeNewAchievements)}</h3>
                    <ul class="earned">{items}</ul>
                }
            });
            EitherOf8::A(view! {
                <div class="verdict ok" role="status">
                    <p class="verdict-title">{move || message(Msg::CodeAccepted)}</p>
                    <div class="verdict-figures">
                        {time.map(|ms| view! { <span class="figure"><b>{move || solve_time(ms, lang.get())}</b></span> })}
                        <span class="figure">
                            <b>{move || count(instructions, lang.get())}</b>
                            <span>{move || message(Msg::CodeInstructions)}</span>
                        </span>
                    </div>
                    <p class=if within { "target met" } else { "target" }>
                        {move || format!(
                            "{} {}: {}",
                            message(Msg::CodeTarget),
                            count(target, lang.get()),
                            message(if within { Msg::CodeWithinTarget } else { Msg::CodeAboveTarget }),
                        )}
                    </p>
                    {previous}
                    {earned}
                </div>
            })
        }
        Verdict::WrongAnswer { test, got } => {
            let mut got_text = String::new();
            super::format::repr(&got, &mut got_text);
            EitherOf8::B(view! {
                <div class="verdict bad" role="status">
                    <p class="verdict-title">{move || format!("{} {}", message(Msg::CodeTestFailed), test + 1)}</p>
                    <dl class="failing">
                        {failing_call.map(|c| view! { <dt>{move || message(Msg::CodeCall)}</dt><dd><code>{c}</code></dd> })}
                        {expected.map(|e| view! { <dt>{move || message(Msg::CodeExpected)}</dt><dd><code>{e}</code></dd> })}
                        <dt>{move || message(Msg::CodeGot)}</dt>
                        <dd><code>{got_text}</code></dd>
                    </dl>
                    {keep_going}
                </div>
            })
        }
        Verdict::CompileError {
            line,
            message: detail,
        } => EitherOf8::C(view! {
            <div class="verdict bad" role="status">
                <p class="verdict-title">
                    {move || match line {
                        Some(line) => format!("{} ({} {line})", message(Msg::CodeCompileError), message(Msg::CodeLine)),
                        None => String::from(message(Msg::CodeCompileError)),
                    }}
                </p>
                <pre class="verdict-detail">{detail}</pre>
                {keep_going}
            </div>
        }),
        Verdict::RuntimeError { kind, .. } if kind == "crash" => EitherOf8::D(view! {
            <div class="verdict bad" role="status">
                <p class="verdict-title">{move || message(Msg::CodeCrash)}</p>
                {keep_going}
            </div>
        }),
        Verdict::RuntimeError {
            test,
            kind,
            message: detail,
        } => EitherOf8::E(view! {
            <div class="verdict bad" role="status">
                <p class="verdict-title">
                    {move || match test {
                        Some(test) => format!("{} {} {}", message(Msg::CodeRuntimeError), message(Msg::CodeInTest), test + 1),
                        None => String::from(message(Msg::CodeRuntimeError)),
                    }}
                </p>
                {failing_call.map(|c| view! { <p><code>{c}</code></p> })}
                <pre class="verdict-detail">{format!("{kind}: {detail}")}</pre>
                {keep_going}
            </div>
        }),
        Verdict::TimeLimit => EitherOf8::F(view! {
            <div class="verdict bad" role="status">
                <p class="verdict-title">{move || message(Msg::CodeTimeLimit)}</p>
                {keep_going}
            </div>
        }),
        Verdict::MemoryLimit => EitherOf8::G(view! {
            <div class="verdict bad" role="status">
                <p class="verdict-title">{move || message(Msg::CodeMemoryLimit)}</p>
                {keep_going}
            </div>
        }),
        Verdict::JudgeError { reason } => EitherOf8::H(view! {
            <div class="verdict bad" role="status">
                <p class="verdict-title">{move || message(Msg::CodeJudgeError)}</p>
                <p class="muted">{reason}</p>
            </div>
        }),
    }
}

/// The code part of the profile: progress per domain and the code achievements.
fn profile_part(
    lang: Signal<Lang>,
    profile: CodeProfile,
    domains: &[CodeDomainSummary],
) -> impl IntoView + use<> {
    let message = move |msg| text(lang.get(), msg);
    let CodeProfile {
        domains: progress,
        achievements,
    } = profile;
    let rows = progress
        .into_iter()
        .map(|d| {
            let summary = domains.iter().find(|s| s.domain.id == d.domain);
            let efficient = d
                .bests
                .iter()
                .filter(|(id, best)| {
                    summary
                        .and_then(|s| s.problems.iter().find(|p| p.id == *id))
                        .is_some_and(|p| best.instructions <= p.target_instructions)
                })
                .count();
            let (solved, total) = (d.solved, d.total);
            let name = summary.map_or_else(
                || api::LocalizedText {
                    de: String::from(d.domain.as_str()),
                    en: String::from(d.domain.as_str()),
                },
                |s| s.domain.name.clone(),
            );
            view! {
                <li class="code-progress-row">
                    <span class="code-progress-name">{move || String::from(localized(&name, lang.get()))}</span>
                    {progress_bar(solved as usize, total as usize)}
                    <span class="muted">
                        {move || format!("{solved} / {total} {} · {efficient} {}", message(Msg::CodeSolved), message(Msg::CodeEfficient))}
                    </span>
                </li>
            }
        })
        .collect_view();
    let achievements = achievements
        .into_iter()
        .map(|state| {
            let (title, condition) = (state.achievement.title, state.achievement.condition);
            let earned = state.earned_ms;
            view! {
                <li class=if earned.is_some() { "achievement earned" } else { "achievement" }>
                    <span class="achievement-title">{move || String::from(localized(&title, lang.get()))}</span>
                    <span class="achievement-note">
                        {move || match earned {
                            Some(ms) => format!("{} {}", message(Msg::CodeEarnedOn), date(ms, lang.get())),
                            None => String::from(localized(&condition, lang.get())),
                        }}
                    </span>
                </li>
            }
        })
        .collect_view();
    view! {
        <section class="card code-profile">
            <h2>{move || message(Msg::Code)}</h2>
            <h3>{move || message(Msg::CodeProgress)}</h3>
            <ul class="code-progress-list">{rows}</ul>
            <h3>{move || message(Msg::CodeAchievements)}</h3>
            <ul class="achievements">{achievements}</ul>
        </section>
    }
}

/// A date in the browser's time zone: `12.12.2026` or `12/12/2026`.
fn date(ms: i64, lang: Lang) -> String {
    let locale = match lang {
        Lang::De => "de-DE",
        Lang::En => "en-GB",
    };
    let date = js_sys::Date::new(&JsValue::from_f64(ms as f64));
    String::from(date.to_locale_date_string(locale, &JsValue::UNDEFINED))
}

fn player_id(ctx: Ctx) -> Option<api::PlayerId> {
    ctx.player.with(|p| p.as_ref().map(|p| p.id))
}

/// The judge's status as the server reports it; unreachable reads as unavailable, and loading as ready.
fn judge_status() -> Signal<JudgeStatus> {
    let status = LocalResource::new(endpoints::status);
    Signal::derive(move || match status.get() {
        None => JudgeStatus::Ready,
        Some(Ok(status)) => status,
        Some(Err(failure)) => {
            leptos::logging::warn!("code judge status failed failure={failure:?}");
            JudgeStatus::Unavailable
        }
    })
}

fn loading_or_error(ctx: Ctx, failure: Option<Failure>) -> impl IntoView {
    match failure {
        None => Either::Left(
            view! { <main class="page"><p class="loading">{move || ctx.text(Msg::Loading)}</p></main> },
        ),
        Some(failure) => Either::Right(view! {
            <main class="page"><p class="error">{move || ctx.failure_text(failure)}</p></main>
        }),
    }
}

pub(crate) fn home_page(ctx: Ctx) -> impl IntoView {
    let player = Memo::new(move |_| player_id(ctx));
    let domains = LocalResource::new(move || endpoints::domains(player.get()));
    let judge = judge_status();
    let lang = Signal::derive(move || ctx.lang.get());
    let open =
        Callback::new(move |(domain, problem)| ctx.go(Screen::CodeProblem { domain, problem }));
    move || match domains.get() {
        None => Either::Left(loading_or_error(ctx, None)),
        Some(Err(failure)) => Either::Left(loading_or_error(ctx, Some(failure))),
        Some(Ok(list)) => Either::Right(untrack(move || home(lang, list, judge, open))),
    }
}

pub(crate) fn problem_page(ctx: Ctx, domain: CodeDomainId, problem: ProblemId) -> impl IntoView {
    let ids = StoredValue::new((domain, problem));
    let loaded = LocalResource::new(move || {
        let (domain, problem) = ids.get_value();
        endpoints::problem(domain, problem)
    });
    let judge = judge_status();
    let lang = Signal::derive(move || ctx.lang.get());
    let back = Callback::new(move |()| ctx.go(Screen::Code));
    let submit = move |attempt: Attempt| {
        let (domain, problem) = ids.get_value();
        let player = untrack(move || player_id(ctx));
        async move {
            let Some(player) = player else {
                return Err(Failure::Unexpected);
            };
            endpoints::submit(Submission {
                player,
                domain,
                problem,
                code: attempt.code,
                elapsed_ms: attempt.elapsed_ms,
                first_submission: attempt.first_submission,
            })
            .await
        }
    };
    move || match loaded.get() {
        None => Either::Left(loading_or_error(ctx, None)),
        Some(Err(failure)) => Either::Left(loading_or_error(ctx, Some(failure))),
        Some(Ok(view)) => Either::Right(untrack(move || {
            problem_screen(lang, view, judge, submit, back)
        })),
    }
}

/// The code part of the profile, loaded on its own, so the profile renders it with one call.
pub(crate) fn profile_section(ctx: Ctx) -> impl IntoView {
    let player = Memo::new(move |_| player_id(ctx));
    let loaded = LocalResource::new(move || {
        let player = player.get();
        async move {
            let Some(player) = player else {
                return Ok(None);
            };
            let profile = endpoints::profile(player).await?;
            let domains = endpoints::domains(None).await?;
            Ok(Some((profile, domains)))
        }
    });
    let lang = Signal::derive(move || ctx.lang.get());
    move || match loaded.get() {
        None | Some(Ok(None)) => EitherOf3::A(()),
        Some(Err(failure)) => {
            EitherOf3::B(view! { <p class="error">{move || ctx.failure_text(failure)}</p> })
        }
        Some(Ok(Some((profile, domains)))) => {
            EitherOf3::C(untrack(move || profile_part(lang, profile, &domains)))
        }
    }
}
