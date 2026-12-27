use std::{
    env,
    process::{Command, ExitCode},
};

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let me = env::current_exe()?;
    let port = me.parent().and_then(|p| p.parent()).ok_or("no build folder")?.join(format!("port{}", env::consts::EXE_SUFFIX));
    let mut cmd = Command::new(port);
    cmd.arg("change").arg(env::var("PORTKIT_GAME")?).arg("bench").args(env::args_os().skip(1));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(if cmd.status()?.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}
