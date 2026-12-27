use std::process::ExitCode;

use anyhow::Context;
use clap::{Parser as ClapParser, Subcommand};

mod codegen;
mod compiler;
mod events;
mod keys;
mod lsp;
mod parser;

#[derive(ClapParser, Debug)]
#[command(version, about, long_about = None)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub struct Args {
  #[command(subcommand)]
  command: Option<Command>,

  /// Input file
  #[arg(short, long, required = true)]
  compile: Option<String>,

  /// Output file
  #[arg(short, long)]
  output: Option<String>,
}

#[derive(Subcommand, Debug)]
enum Command {
  /// Run the language server, which editors use to show errors and event parameters
  Lsp,
}

/// Enough for the deepest expressions that the parser allows. The main thread's size depends on
/// the operating system.
const STACK_SIZE: usize = 16 * 1024 * 1024;

// FIXME: Implement proper CLI
fn main() -> ExitCode {
  let args = Args::parse();
  let result = std::thread::Builder::new()
    .stack_size(STACK_SIZE)
    .spawn(|| run(args))
    .expect("Threads should be available")
    .join();
  match result {
    Ok(Ok(true)) => ExitCode::SUCCESS,
    Ok(Err(error)) => {
      eprintln!("error: {:#}", error);
      ExitCode::FAILURE
    }
    // What went wrong has been printed already
    Ok(Ok(false)) | Err(_) => ExitCode::FAILURE,
  }
}

/// Do what the arguments ask for. Returns whether that worked, unless there is an error to print.
fn run(args: Args) -> Result<bool, anyhow::Error> {
  match (args.command, args.compile) {
    (Some(Command::Lsp), _) => lsp::run().map(|()| true),
    (None, Some(input)) => compile(&input, args.output.as_deref()),
    (None, None) => unreachable!("The input file is required without a command"),
  }
}

/// Compile a file. Returns whether that worked, after printing what is wrong with the file.
fn compile(path: &str, output: Option<&str>) -> Result<bool, anyhow::Error> {
  let input = std::fs::read_to_string(path).with_context(|| format!("Failed to read {}", path))?;
  let parsed = parser::Parser::new().parse_with_recovery(&input);
  for error in &parsed.errors {
    eprintln!("error: {}:{}", path, error);
  }
  if !parsed.errors.is_empty() {
    return Ok(false);
  }

  let mut compiler = compiler::Compiler::new_for_file(parsed.program, path.as_ref());
  let result = compiler.compile();
  for warning in compiler.warnings() {
    eprintln!("warning: {}", warning);
  }
  let program = match result {
    Ok(program) => program,
    Err(errors) => {
      for error in errors {
        eprintln!("error: {}", error.full_message);
      }
      return Ok(false);
    }
  };
  let generator = codegen::CWBlockScriptGenerator::new();
  let script = generator.generate(program);
  match output {
    Some(output_path) => {
      std::fs::write(output_path, script)
        .with_context(|| format!("Failed to write {}", output_path))?;
    }
    None => {
      println!("{}", script);
    }
  };
  Ok(true)
}
