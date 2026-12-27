use std::process::ExitCode;

use anyhow::Context;
use clap::Parser as ClapParser;

mod codegen;
mod compiler;
mod events;
mod keys;
mod parser;

#[derive(ClapParser, Debug)]
#[command(version, about, long_about = None)]
pub struct Args {
  /// Input file
  #[arg(short, long)]
  compile: String,

  /// Output file
  #[arg(short, long)]
  output: Option<String>,
}

// FIXME: Implement proper CLI
fn main() -> ExitCode {
  match run(Args::parse()) {
    Ok(()) => ExitCode::SUCCESS,
    Err(error) => {
      eprintln!("error: {:#}", error);
      ExitCode::FAILURE
    }
  }
}

fn run(args: Args) -> Result<(), anyhow::Error> {
  // Read file ./test.lxs

  let input = std::fs::read_to_string(&args.compile)
    .with_context(|| format!("Failed to read {}", args.compile))?;
  let mut parser = parser::Parser::new();
  let syntax_tree = parser
    .parse_program_from_str(&input)
    .with_context(|| format!("Failed to parse {}", args.compile))?;
  let mut compiler = compiler::Compiler::new_for_file(syntax_tree, args.compile.as_ref());
  let result = compiler.compile();
  for warning in compiler.warnings() {
    eprintln!("warning: {}", warning);
  }
  let program = result?;
  let generator = codegen::CWBlockScriptGenerator::new();
  let script = generator.generate(program);
  match &args.output {
    Some(output_path) => {
      std::fs::write(output_path, script)
        .with_context(|| format!("Failed to write {}", output_path))?;
    }
    None => {
      println!("{}", script);
    }
  };
  Ok(())
}
