//! OS-specific process tree and listening socket queries for the close guard.
#[cfg(unix)]
use anyhow::Context;
use anyhow::{Result, ensure};
#[cfg(windows)]
use std::env;
use std::{collections::BTreeSet, process::Command};

#[cfg(unix)]
pub(super) fn descendants(root: u32) -> Result<Vec<u32>> {
    use std::collections::HashMap;
    let result = Command::new("/bin/ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output()?;
    ensure!(result.status.success(), "无法检查进程树");
    let mut children = HashMap::<u32, Vec<u32>>::new();
    for row in String::from_utf8_lossy(&result.stdout).lines() {
        let mut fields = row.split_whitespace().filter_map(|s| s.parse::<u32>().ok());
        if let (Some(pid), Some(parent)) = (fields.next(), fields.next()) {
            children.entry(parent).or_default().push(pid);
        }
    }
    let mut pids = vec![root];
    let mut index = 0;
    while index < pids.len() {
        if let Some(mut next) = children.remove(&pids[index]) {
            pids.append(&mut next);
        }
        index += 1;
    }
    Ok(pids)
}

#[cfg(all(unix, not(target_os = "linux")))]
pub(super) fn listening_ports(pid: u32) -> Result<Vec<u16>> {
    let pids = descendants(pid)?
        .into_iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let out = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-p", &pids, "-iTCP", "-sTCP:LISTEN", "-Fn"])
        .output()?;
    // lsof uses status 1 and no diagnostics when there are no matches.
    ensure!(
        out.status.success() || (out.status.code() == Some(1) && out.stderr.is_empty()),
        "无法读取进程监听端口"
    );
    let mut ports = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(address) = line.strip_prefix('n') {
            let port = address.rsplit_once(':').context("无法识别监听地址")?.1;
            ports.insert(port.parse::<u16>()?);
        }
    }
    Ok(ports.into_iter().collect())
}

#[cfg(target_os = "linux")]
pub(super) fn listening_ports(pid: u32) -> Result<Vec<u16>> {
    use std::{fs, io};
    let mut sockets = BTreeSet::new();
    for p in descendants(pid)? {
        let descriptors = match fs::read_dir(format!("/proc/{p}/fd")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            other => other?,
        };
        for fd in descriptors {
            let link = match fs::read_link(fd?.path()) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                other => other?,
            };
            if let Some(inode) = link
                .to_str()
                .and_then(|s| s.strip_prefix("socket:["))
                .and_then(|s| s.strip_suffix(']'))
            {
                sockets.insert(inode.to_owned());
            }
        }
    }
    let mut ports = BTreeSet::new();
    for name in ["tcp", "tcp6"] {
        let table = match fs::read_to_string(format!("/proc/net/{name}")) {
            Err(e) if name == "tcp6" && e.kind() == io::ErrorKind::NotFound => continue,
            other => other?,
        };
        for line in table.lines().skip(1) {
            let cols: Vec<_> = line.split_ascii_whitespace().collect();
            if cols.len() >= 10 && cols[3] == "0A" && sockets.contains(cols[9]) {
                let hex = cols[1].rsplit_once(':').context("无法识别监听地址")?.1;
                ports.insert(u16::from_str_radix(hex, 16)?);
            }
        }
    }
    Ok(ports.into_iter().collect())
}

#[cfg(windows)]
pub(super) fn system_tool(tool: &str) -> Command {
    use std::ffi::OsString;
    use std::os::windows::process::CommandExt;
    let root = env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows"));
    let mut cmd = Command::new(std::path::PathBuf::from(root).join("System32").join(tool));
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    cmd
}

#[cfg(windows)]
pub(super) fn listening_ports(pid: u32) -> Result<Vec<u16>> {
    let script = format!(
        r#"
        $ErrorActionPreference='Stop'
        $ids=@({pid})
        $tree=Get-CimInstance Win32_Process
        for($i=0; $i -lt $ids.Count; $i++) {{
            $ids+=@($tree | Where-Object {{ $_.ParentProcessId -eq $ids[$i] -and $_.ProcessId -notin $ids }} | ForEach-Object ProcessId)
        }}
        Get-NetTCPConnection -State Listen | Where-Object OwningProcess -in $ids | ForEach-Object LocalPort
    "#
    );
    let out = system_tool(r"WindowsPowerShell\v1.0\powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()?;
    ensure!(out.status.success(), "无法读取进程监听端口");
    let ports: BTreeSet<u16> = String::from_utf8(out.stdout)?
        .split_ascii_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    Ok(ports.into_iter().collect())
}
