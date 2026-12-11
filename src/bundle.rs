use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::process::Command;

const MARKER: &[u8; 8] = b"FLYKIT01";
const FOOTER_BYTES: u64 = 16;

fn payload(file: &mut File) -> io::Result<Option<(u64, u64)>> {
    let len = file.metadata()?.len();
    if len < FOOTER_BYTES {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-(FOOTER_BYTES as i64)))?;
    let mut footer = [0u8; FOOTER_BYTES as usize];
    file.read_exact(&mut footer)?;
    if &footer[8..] != MARKER {
        return Ok(None);
    }
    let archive_len = u64::from_le_bytes(footer[..8].try_into().unwrap());
    let start = (len - FOOTER_BYTES)
        .checked_sub(archive_len)
        .filter(|start| *start > 0 && archive_len > 0)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "EXE 内的 Fusion 包不完整"))?;
    Ok(Some((start, archive_len)))
}

pub fn copy_launcher(source: &Path, target: &Path) -> io::Result<()> {
    let mut input = File::open(source)?;
    let len = payload(&mut input)?.map_or(input.metadata()?.len(), |(start, _)| start);
    input.rewind()?;
    io::copy(&mut input.take(len), &mut File::create(target)?)?;
    Ok(())
}

pub fn install(target: &Path) -> io::Result<bool> {
    let mut input = File::open(std::env::current_exe()?)?;
    let Some((start, len)) = payload(&mut input)? else {
        return Ok(false);
    };
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::other("运行目录缺少父路径"))?;
    let stage = tempfile::Builder::new()
        .prefix("fusion-stage-")
        .tempdir_in(parent)?;
    let mut zip = tempfile::Builder::new()
        .suffix(".zip")
        .tempfile_in(parent)?;
    input.seek(SeekFrom::Start(start))?;
    if io::copy(&mut input.take(len), &mut zip)? != len {
        return Err(io::Error::other("EXE 内的 Fusion 包不完整"));
    }
    let zip = zip.into_temp_path();
    let windows =
        std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("找不到 Windows 目录"))?;
    let tar = Path::new(&windows).join("System32/tar.exe");
    let mut command = Command::new(tar);
    command.arg("-xf").arg(&*zip).arg("-C").arg(stage.path());
    crate::platform::hide_window(&mut command);
    if !command.status()?.success() || !crate::fusion::engine::has_kit(stage.path()) {
        return Err(io::Error::other("无法解压 EXE 内的 Fusion 包"));
    }
    std::fs::rename(stage.path(), target)?;
    Ok(true)
}
