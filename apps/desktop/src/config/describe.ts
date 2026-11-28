import type { ConfigDiagnostic } from "../lib/ipc";

/** A problem of the configuration in one line: `config.toml:3:8: font.size: expected ...`. */
export function describeDiagnostic(problem: ConfigDiagnostic): string {
  let where = problem.file;
  if (problem.line !== null) {
    where += `:${String(problem.line)}`;
    if (problem.column !== null) where += `:${String(problem.column)}`;
  }
  const key = problem.key === null ? "" : `${problem.key}: `;
  return `${where}: ${key}${problem.message}`;
}
