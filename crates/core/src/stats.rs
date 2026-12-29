//! Which programs take the most: helpers are counted to the app they work for.
use std::collections::{HashMap, HashSet};

/// A process. Its number alone may soon belong to another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Instance {
    pub pid: u32,
    /// When it was started; 0 if nobody knows.
    pub started: u64,
}
/// A program and all that works for it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Process {
    /// Its path, or only its name when Windows does not tell more.
    pub exe: String,
    pub cpu: f32,
    pub memory: u64,
    pub gpu: f32,
    /// Its own processes come before those of its helpers.
    pub all: Vec<Instance>,
    /// One of them has a window.
    pub window: bool,
}
/// What programs can take a lot of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Memory,
    Cpu,
    Gpu,
}
#[derive(Debug, PartialEq)]
pub struct Sample {
    pub id: Instance,
    pub parent: u32,
    pub exe: String,
    /// A shell that only runs a command or a script, see `runs_script`.
    pub scripted: bool,
    pub cpu: f32,
    pub memory: u64,
}

/// One process in the list Windows makes of all of them.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub id: Instance,
    pub parent: u32,
    pub name: String,
    /// What it has in memory for itself alone, as the Task Manager counts it.
    pub memory: u64,
    /// Processor time so far, in units of 100 ns.
    pub used: u64,
}
/// The answer of `NtQuerySystemInformation` for the processes (64 bits). `base`: where it was in memory, for the names
/// are given as addresses in it.
pub fn entries(b: &[u8], base: usize) -> Vec<Entry> {
    fn number(b: &[u8], at: usize) -> Option<u64> {
        Some(u64::from_le_bytes(b.get(at..at.checked_add(8)?)?.try_into().ok()?))
    }
    let one = |e: &[u8]| {
        let at = (number(e, 64)? as usize).checked_sub(base);
        let text = at.and_then(|at| b.get(at..at + (number(e, 56)? & 0xFFFF) as usize)).unwrap_or(&[]);
        let name = String::from_utf16_lossy(&text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
        let id = Instance { pid: number(e, 80)? as u32, started: number(e, 32)? };
        Some((number(e, 0)? as u32 as usize, Entry { id, parent: number(e, 88)? as u32, name, memory: number(e, 8)?, used: number(e, 40)? + number(e, 48)? }))
    };
    let (mut out, mut at) = (vec![], 0);
    while let Some((next, e)) = b.get(at..).and_then(one) {
        out.push(e);
        if next == 0 {
            break;
        }
        at += next;
    }
    out
}

fn name(exe: &str) -> &str {
    exe.rsplit(['\\', '/']).next().unwrap_or(exe)
}
/// What starts programs that have nothing to do with it. Our own bar does, too.
fn launcher(exe: &str) -> bool {
    const ALL: [&str; 15] = [
        "explorer.exe",
        "services.exe",
        "svchost.exe",
        "wininit.exe",
        "winlogon.exe",
        "userinit.exe",
        "smss.exe",
        "csrss.exe",
        "sihost.exe",
        "runtimebroker.exe",
        "dllhost.exe",
        "taskhostw.exe",
        "system",
        "smooth.exe",
        crate::EXE,
    ];
    ALL.iter().any(|l| name(exe).eq_ignore_ascii_case(l))
}
fn dir(exe: &str) -> Option<&str> {
    exe.rsplit_once(['\\', '/']).map(|(d, _)| d)
}
fn same_dir(a: &str, b: &str) -> bool {
    matches!((dir(a), dir(b)), (Some(da), Some(db)) if da.eq_ignore_ascii_case(db))
}
/// Third-party launchers and terminals whose children in another directory are independent apps.
fn app_launcher(exe: &str) -> bool {
    const ALL: [&str; 17] = [
        "listary.exe",
        "powertoys.powerlauncher.exe",
        "flow.launcher.exe",
        "everything.exe",
        "fluentsearch.exe",
        "keypirinha.exe",
        "keypirinha-x64.exe",
        "ueli.exe",
        "wox.exe",
        "launchy.exe",
        "windowsterminal.exe",
        "wt.exe",
        "openconsole.exe",
        "wezterm-gui.exe",
        "alacritty.exe",
        "tabby.exe",
        "mintty.exe",
    ];
    ALL.iter().any(|l| name(exe).eq_ignore_ascii_case(l))
}
/// User shells that commonly launch unrelated apps, unless they only run a script. `cmd.exe` stays out so its helpers still fold into
/// their app.
pub fn is_shell(exe: &str) -> bool {
    const ALL: [&str; 6] = ["pwsh.exe", "powershell.exe", "bash.exe", "zsh.exe", "fish.exe", "nu.exe"];
    ALL.iter().any(|l| name(exe).eq_ignore_ascii_case(l))
}
/// Whether a shell was started to run a command or a script, and not for somebody to type into: by its command line.
pub fn runs_script(exe: &str, command: &str) -> bool {
    let mut quoted = false;
    let mut words = |s: &str| {
        let end = |c: char| {
            quoted ^= c == '"';
            c.is_whitespace() && !quoted
        };
        s.split(end).map(|w| w.replace('"', "")).filter(|w| !w.is_empty()).collect::<Vec<_>>()
    };
    // Its own path comes first, and not everybody puts one with spaces in quotes.
    let args = match command.split_at_checked(exe.len()) {
        Some((own, rest)) if own.eq_ignore_ascii_case(exe) => words(rest),
        _ => words(command).into_iter().skip(1).collect(),
    };
    let shell = name(exe).to_lowercase();
    if shell == "pwsh.exe" || shell == "powershell.exe" {
        powershell_script(&args)
    } else {
        unix_script(&shell, &args)
    }
}
/// It takes every beginning of an option that can only mean that one, and some short names besides.
fn powershell_script(args: &[String]) -> bool {
    let mut args = args.iter().map(|a| a.to_lowercase());
    let mut stays = false;
    while let Some(a) = args.next() {
        let Some(o) = a.strip_prefix(['-', '/']).map(|o| o.trim_start_matches('-')).filter(|o| !o.is_empty()) else { return !stays };
        let is = |full: &str, least: usize| o.len() >= least && full.starts_with(o);
        if is("noexit", 3) {
            stays = true;
        } else if is("noninteractive", 4) || is("servermode", 1) {
            return true;
        } else if is("command", 1) {
            // From a pipe, after which it has nobody to stay for.
            return !stays || args.next().is_some_and(|a| a == "-");
        } else if is("file", 1) || is("encodedcommand", 1) || o == "ec" {
            return !stays;
        } else if is("interactive", 1) {
        } else if [
            "version",
            "windowstyle",
            "workingdirectory",
            "outputformat",
            "inputformat",
            "executionpolicy",
            "psconsolefile",
            "settingsfile",
            "custompipename",
            "configurationname",
            "configurationfile",
        ]
        .iter()
        .any(|v| v.starts_with(o))
            || ["ep", "if", "of", "wd"].contains(&o)
        {
            args.next();
        }
    }
    false
}
fn unix_script(shell: &str, args: &[String]) -> bool {
    let with_value: &[&str] = match shell {
        "nu.exe" => &["-e", "--execute", "--config", "--env-config", "--plugin-config", "-I", "--include-path", "-m", "--table-mode", "--log-level", "--log-target"],
        "fish.exe" => &["-C", "--init-command", "-d", "--debug", "-o", "--debug-output", "-f", "--features", "-p", "--profile", "--profile-startup"],
        _ => &["-o", "+o", "-O", "+O", "--rcfile", "--init-file"],
    };
    let mut args = args.iter();
    while let Some(a) = args.next() {
        if with_value.contains(&a.as_str()) {
            args.next();
        } else if a.starts_with("--") {
            if a.starts_with("--command") {
                return true;
            }
        } else if !a.starts_with(['-', '+']) || a.contains('c') {
            return true;
        }
    }
    false
}
/// The process this one works for, or itself.
fn owner<'a>(s: &'a Sample, all: &HashMap<u32, &'a Sample>, windows: &HashSet<u32>) -> &'a Sample {
    let mut now = s;
    // Whoever takes more steps than there are processes goes in circles.
    for _ in all {
        // A window of its own makes it an app, no matter who started it.
        if windows.contains(&now.id.pid) || launcher(&now.exe) {
            return now;
        }
        // The number of one that is gone may belong to a newer process.
        // Do not attribute across third-party launchers or interactive shells into another directory.
        let typed_into = |s: &Sample| is_shell(&s.exe) && !s.scripted;
        let allowed = |p: &&&Sample| {
            let across_boundary = app_launcher(&p.exe) || typed_into(p) || typed_into(now);
            now.id.started != 0 && p.id.started != 0 && p.id.started <= now.id.started && !launcher(&p.exe) && (!across_boundary || same_dir(&now.exe, &p.exe))
        };
        match all.get(&now.parent).filter(allowed) {
            Some(p) => now = p,
            None => return now,
        }
    }
    s
}

/// The `n` programs that take the most. `gpu`: what some processes ask of the graphics card together.
pub fn top(samples: &[Sample], windows: &HashSet<u32>, n: usize, by: By, gpu: impl Fn(&[Instance]) -> f32) -> Vec<Process> {
    let all: HashMap<_, _> = samples.iter().map(|s| (s.id.pid, s)).collect();
    let mut apps: HashMap<String, Process> = HashMap::new();
    for s in samples {
        let own = owner(s, &all, windows);
        let app = apps.entry(own.exe.to_lowercase()).or_insert_with(|| Process { exe: own.exe.clone(), ..Default::default() });
        app.cpu += s.cpu;
        app.memory += s.memory;
        app.window |= windows.contains(&s.id.pid);
        let at = if own.id == s.id { 0 } else { app.all.len() };
        app.all.insert(at, s.id);
    }
    let mut out: Vec<_> = apps.into_values().collect();
    if by == By::Gpu {
        out.iter_mut().for_each(|p| p.gpu = gpu(&p.all));
        out.retain(|p| p.gpu > 0.0);
    }
    out.sort_by(|a, b| {
        let first = match by {
            By::Memory => std::cmp::Ordering::Equal,
            By::Cpu => b.cpu.total_cmp(&a.cpu),
            By::Gpu => b.gpu.total_cmp(&a.gpu),
        };
        first.then(b.memory.cmp(&a.memory)).then_with(|| a.exe.cmp(&b.exe))
    });
    out.truncate(n);
    out
}

/// Whether one of these lists may offer to end it: neither the bar nor the desktop, and of what belongs to Windows only
/// what somebody opened. `windows`: its folder; `own`: our own program.
pub fn may_end(p: &Process, windows: &str, own: &str) -> bool {
    let (exe, windows) = (p.exe.to_lowercase(), windows.to_lowercase());
    let desktop = ["explorer.exe", "applicationframehost.exe", "shellexperiencehost.exe", "startmenuexperiencehost.exe"].contains(&name(&exe));
    // One without a path cannot be opened, let alone ended.
    exe.contains('\\') && !desktop && !name(&exe).eq_ignore_ascii_case(name(own)) && (p.window || !exe.starts_with(&windows))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(pid: u32, parent: u32, exe: &str, cpu: f32, memory: u64) -> Sample {
        Sample { id: Instance { pid, started: pid as u64 }, parent, exe: exe.into(), scripted: false, cpu, memory }
    }
    /// Names, loads and memory of the programs, the hungriest first.
    fn list<const N: usize>(all: [Sample; N], windows: &[u32]) -> Vec<(String, f32, u64)> {
        let v = top(&all, &windows.iter().copied().collect(), 9, By::Cpu, |_| 0.0);
        assert_eq!(v.iter().map(|p| p.all.len()).sum::<usize>(), N, "each process counts once");
        v.into_iter().map(|p| (p.exe, p.cpu, p.memory)).collect()
    }
    fn is(exe: &str, cpu: f32, memory: u64) -> (String, f32, u64) {
        (exe.into(), cpu, memory)
    }

    #[test]
    fn helpers_and_their_helpers_count_to_the_app() {
        // In no order, as Windows lists them.
        let all = [sample(30, 20, "node.exe", 0.25, 30), sample(10, 1, r"C:\App\app.exe", 0.0, 10), sample(20, 10, "cmd.exe", 0.125, 20), sample(50, 1, "other.exe", 0.25, 90)];
        assert_eq!(list(all, &[10]), [is(r"C:\App\app.exe", 0.375, 60), is("other.exe", 0.25, 90)]);
        // The same helper for two apps, and two copies of one app.
        let all = [sample(10, 1, "a.exe", 0.0, 1), sample(20, 1, "b.exe", 0.0, 2), sample(30, 10, "h.exe", 0.5, 3), sample(40, 20, "h.exe", 0.25, 4), sample(50, 1, "A.EXE", 0.125, 5)];
        assert_eq!(list(all, &[]), [is("a.exe", 0.625, 9), is("b.exe", 0.25, 6)]);
    }
    #[test]
    fn what_a_launcher_starts_is_an_app_of_its_own() {
        for launcher in [r"C:\Windows\Explorer.EXE", "svchost.exe", r"C:\Programs\Smooth\smooth.exe", r"C:\Programs\Mokabar\mokabar.exe"] {
            assert_eq!(list([sample(10, 1, launcher, 0.0, 10), sample(20, 10, "app.exe", 0.5, 20)], &[]), [is("app.exe", 0.5, 20), is(launcher, 0.0, 10)]);
        }
        // So is whatever has a window.
        let all = [sample(10, 1, "store.exe", 0.125, 10), sample(20, 10, "game.exe", 0.5, 20), sample(30, 20, "helper.exe", 0.25, 30)];
        assert_eq!(list(all, &[20]), [is("game.exe", 0.75, 50), is("store.exe", 0.125, 10)]);
    }
    #[test]
    fn third_party_launcher_keeps_own_helpers_but_not_launched_apps() {
        let all = [
            sample(10, 1, r"C:\Program Files\Listary\Listary.exe", 0.0, 240),
            sample(11, 10, r"C:\Program Files\Listary\Listary.Service.exe", 0.0, 20),
            sample(12, 11, r"C:\Program Files\Listary\ListaryHookHost64.exe", 0.0, 10),
            sample(20, 10, r"C:\Program Files\PowerShell\7\pwsh.exe", 0.0, 80),
            sample(30, 20, r"C:\Users\me\.opencode\opencode.exe", 0.0, 500),
            sample(40, 30, r"C:\Windows\System32\conhost.exe", 0.0, 15),
        ];
        assert_eq!(
            list(all, &[10]),
            [is(r"C:\Users\me\.opencode\opencode.exe", 0.0, 515), is(r"C:\Program Files\Listary\Listary.exe", 0.0, 270), is(r"C:\Program Files\PowerShell\7\pwsh.exe", 0.0, 80)]
        );
    }
    #[test]
    fn unlisted_launcher_spawning_shell_does_not_absorb_it() {
        let all = [sample(10, 1, r"C:\Tools\Launcher.exe", 0.0, 50), sample(20, 10, r"C:\Program Files\PowerShell\7\pwsh.exe", 0.0, 40), sample(30, 20, r"C:\Apps\tool.exe", 0.0, 100)];
        assert_eq!(list(all, &[10]), [is(r"C:\Apps\tool.exe", 0.0, 100), is(r"C:\Tools\Launcher.exe", 0.0, 50), is(r"C:\Program Files\PowerShell\7\pwsh.exe", 0.0, 40)]);
    }
    #[test]
    fn a_shell_that_runs_a_script_works_for_its_app() {
        let (app, shell, tool) = (r"C:\App\app.exe", r"C:\Program Files\PowerShell\7\pwsh.exe", r"C:\Tools\node.exe");
        let all = |scripted| [sample(10, 1, app, 0.0, 50), Sample { scripted, ..sample(20, 10, shell, 0.0, 40) }, sample(30, 20, tool, 0.0, 100)];
        assert_eq!(list(all(true), &[10]), [is(app, 0.0, 190)]);
        assert_eq!(list(all(false), &[10]).len(), 3);
        // One that somebody started from a launcher is still no part of that.
        let all = [sample(10, 1, r"C:\Tools\Listary.exe", 0.0, 50), Sample { scripted: true, ..sample(20, 10, shell, 0.0, 40) }];
        assert_eq!(list(all, &[]).len(), 2);
    }
    #[test]
    fn the_command_line_tells_what_a_shell_is_for() {
        let ps = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
        for args in [
            "",
            "-NoLogo -NoProfile",
            "-ExecutionPolicy Bypass -WindowStyle Normal",
            "-ep Bypass -wd C:\\Work",
            r#"-noexit -command "try { . \"C:\Code\shellIntegration.ps1\" } catch {}""#,
            r"-NoExit -File C:\profile.ps1",
        ] {
            assert!(!runs_script(ps, &format!("\"{ps}\" {args}")), "{args}");
        }
        for args in ["-Command ls", "-NoP -c ls", "/c ls", r"-ep Bypass -File C:\a.ps1", "-enc ZABpAHIA", "-ec ZABpAHIA", r"C:\a.ps1", "-NonInteractive -NoLogo", "-NoExit -Command -", "ls"] {
            assert!(runs_script(ps, &format!("powershell {args}")), "{args}");
        }
        let bash = r"C:\Program Files\Git\usr\bin\bash.exe";
        for args in ["", "--login -i", "-l", r"--init-file C:\Code\shellIntegration-bash.sh", "-o vi"] {
            assert!(!runs_script(bash, &format!("\"{bash}\" {args}")), "{args}");
        }
        for args in ["-c ls", "-lc 'ls -l'", "-c -l ls", "--login -c ls", "build.sh", "--norc ./build.sh", "-e build.sh"] {
            assert!(runs_script(bash, &format!("\"{bash}\" {args}")), "{args}");
        }
        assert!(!runs_script(bash, bash), "the path has a space and no quotes");
        assert!(runs_script(bash, &format!("{bash} -c ls")));
        assert!(!runs_script("nu.exe", "nu -e ls") && runs_script("nu.exe", "nu --commands ls"));
        assert!(!runs_script("fish.exe", "fish -C ls") && runs_script("fish.exe", "fish --command=ls"));
        assert!(!runs_script("pwsh.exe", "") && !runs_script("pwsh.exe", "\""));
    }
    #[test]
    fn a_number_that_was_used_again_is_no_parent() {
        let all = [sample(20, 30, "child.exe", 0.5, 20), sample(30, 1, "newer.exe", 0.25, 30), sample(40, 99, "orphan.exe", 0.125, 1)];
        assert_eq!(list(all, &[]).len(), 3);
        let mut old = sample(10, 1, "unknown.exe", 0.0, 1);
        old.id.started = 0;
        assert_eq!(list([old, sample(20, 10, "child.exe", 0.5, 20)], &[]).len(), 2);
        // Neither do those that are the parents of each other go round for ever.
        let mut circle = [sample(10, 20, "a.exe", 0.5, 1), sample(20, 10, "b.exe", 0.25, 2), sample(30, 30, "c.exe", 0.125, 3)];
        circle.iter_mut().for_each(|s| s.id.started = 1);
        assert_eq!(list(circle, &[]).len(), 3);
    }
    #[test]
    fn the_list_is_in_the_order_that_was_asked_for() {
        let all = [sample(10, 1, "a.exe", 0.5, 1), sample(20, 10, "helper.exe", 0.0, 1), sample(30, 1, "b.exe", 0.25, 9), sample(40, 1, "c.exe", 0.0, 5)];
        let names = |by| {
            let gpu = |all: &[Instance]| if all.iter().any(|i| i.pid >= 40) { 0.5 } else { all.len() as f32 * 0.1 - 0.1 };
            top(&all, &[30].into(), 2, by, gpu).into_iter().map(|p| (p.exe, p.window)).collect::<Vec<_>>()
        };
        assert_eq!(names(By::Cpu), [("a.exe".into(), false), ("b.exe".into(), true)]);
        assert_eq!(names(By::Memory), [("b.exe".into(), true), ("c.exe".into(), false)]);
        assert_eq!(names(By::Gpu), [("c.exe".into(), false), ("a.exe".into(), false)], "only those that use it");
        let a = &top(&all, &HashSet::new(), 1, By::Cpu, |_| 0.0)[0];
        assert_eq!(a.all.iter().map(|i| i.pid).collect::<Vec<_>>(), [10, 20]);
    }
    #[test]
    fn nothing_windows_or_the_bar_need_can_be_ended() {
        let may = |exe: &str, window| may_end(&Process { exe: exe.into(), window, ..Default::default() }, r"C:\Windows", r"D:\Smooth\smooth.exe");
        assert!(may(r"C:\Programs\Editor.exe", false) && may(r"c:\windows\System32\mspaint.exe", true));
        for no in [r"C:\WINDOWS\System32\audiodg.exe", "MsMpEng.exe", "System"] {
            assert!(!may(no, false), "{no}");
        }
        for never in [r"C:\Windows\explorer.exe", r"C:\Windows\System32\ApplicationFrameHost.exe", r"C:\Old\Smooth.exe"] {
            assert!(!may(never, true), "{never}");
        }
    }
    #[test]
    fn the_list_of_windows_is_read() {
        const BASE: usize = 0x10_0000;
        let mut b = vec![0u8; 320];
        for (at, next, pid, text) in [(0usize, 160u32, 4u64, ""), (160, 0, 77, "ąb.exe")] {
            let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            b[at..at + 4].copy_from_slice(&next.to_le_bytes());
            for (k, v) in [(8, pid * 1000), (32, 5), (40, 20), (48, 30), (56, 0xFF_0000 | text.len() as u64), (64, if pid == 4 { 0 } else { BASE + at + 100 } as u64), (80, pid), (88, 3)] {
                b[at + k..at + k + 8].copy_from_slice(&v.to_le_bytes());
            }
            b[at + 100..at + 100 + text.len()].copy_from_slice(&text);
        }
        let entry = |pid, name: &str| Entry { id: Instance { pid, started: 5 }, parent: 3, name: name.into(), memory: pid as u64 * 1000, used: 50 };
        assert_eq!(entries(&b, BASE), [entry(4, ""), entry(77, "ąb.exe")]);
        assert_eq!(entries(&b[..200], BASE), [entry(4, "")]);
        assert_eq!(entries(&b, 7)[1].name, "", "an address from elsewhere is not followed");
        assert_eq!(entries(&[], 0), []);
    }
}
