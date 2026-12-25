// Parts of the original daemon that only look at processes, records and sockets from outside. The Rust daemon keeps
// its records in the same form, so they work with it too. The package does not export them.
export { currentBootId } from "../../node_modules/@getpaseo/server/dist/server/server/pid-lock.js";
export { connectTerminalWorker } from "../../node_modules/@getpaseo/server/dist/server/terminal/terminal-worker-client.js";
export {
  classifyTerminalProgramProcess,
  identifyTerminalWorker,
  type IdentifyTerminalWorkerOptions,
  type ProcessOwnership,
  type WorkerOwnership,
} from "../../node_modules/@getpaseo/server/dist/server/terminal/terminal-worker-ownership.js";
export { createTerminalWorkerProcessInspector } from "../../node_modules/@getpaseo/server/dist/server/terminal/terminal-worker-processes.js";
export { reapTerminalWorkers } from "../../node_modules/@getpaseo/server/dist/server/terminal/terminal-worker-reaper.js";
export {
  listTerminalWorkerRecords,
  type TerminalWorkerRecord,
  writeTerminalCleanupRecord,
  writeTerminalWorkerRecord,
} from "../../node_modules/@getpaseo/server/dist/server/terminal/terminal-worker-record.js";
export { resolveTerminalWorkerSocketPath } from "../../node_modules/@getpaseo/server/dist/server/terminal/terminal-worker-socket-path.js";
