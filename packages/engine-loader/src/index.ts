// @kit/engine-loader public API: the generic local-first engine around an app's WASM core.

export {
  type ActOptions,
  AppState,
  afterTransition,
  attachEngine,
  type BindOptions,
  bindApp,
  createAppState,
  shareStructure,
} from './app-state.svelte';
export {
  type ApplyReport,
  type CallResult,
  type ChangeReason,
  Engine,
  type EngineChange,
  type EngineOptions,
  memoryStore,
} from './engine';
export { isUuid, uuidv7 } from './ids';
export {
  DB_VERSION,
  IdbOpStore,
  MemoryOpStore,
  MIGRATIONS,
  type OpStore,
  openStore,
  type RemoteOp,
} from './store';
export {
  type PullResponse,
  type PushResponse,
  readSse,
  SyncClient,
  type SyncConfig,
  type SyncOptions,
  type SyncState,
  type SyncStatus,
} from './sync';
export { civilDate, deviceTimeZone, nextDayBoundary, tzOffsetMinutes } from './time';
export type { AnyCommands, CommandMap, CommandName, Input, OpWire, Output } from './types';
export {
  type CommandDef,
  EngineError,
  loadWasm,
  toEngineError,
  type WasmEngine,
  type WasmImporter,
  type WasmModule,
  type WasmSource,
} from './wasm';
