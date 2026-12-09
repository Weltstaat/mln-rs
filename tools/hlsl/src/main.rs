//! Spike: compiles each program's HLSL ahead of time, with DXC, to the
//! SPIR-V that the Vulkan backend specializes and the DXIL that the D3D12
//! backend reads its variant into from root constants, and writes them
//! beside the program's source with a stamp of what they were compiled from.
//!
//! `mln-hlsl` compiles (DXC from `$DXC`, or `dxc` on the path); `mln-hlsl
//! --check` checks, without DXC, that each stamp matches what the sources
//! compose to now, as the crate's test does.

#[cfg(not(any(all(target_vendor = "apple", not(target_os = "macos")), target_family = "wasm")))]
mod generate;

#[cfg(not(any(all(target_vendor = "apple", not(target_os = "macos")), target_family = "wasm")))]
fn main() -> std::process::ExitCode {
    let check = std::env::args().any(|argument| argument == "--check");
    let result = if check { generate::check() } else { generate::generate() };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mln-hlsl: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(any(all(target_vendor = "apple", not(target_os = "macos")), target_family = "wasm"))]
fn main() {}
