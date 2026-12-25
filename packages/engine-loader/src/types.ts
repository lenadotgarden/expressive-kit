// Types shared by the engine, sync client and the generated command map of an app.

/**
 * A command table `name -> { scope?, input, output }`. Apps generate it (`scripts/gen-types.mjs`); any object type
 * (interface or alias) of that shape is accepted.
 */
export type CommandMap = object;
/** The loosest command table (untyped use). */
export type AnyCommands = Record<
  string,
  { scope?: 'read' | 'write' | 'admin'; input: unknown; output: unknown }
>;

/** The command names of a map. */
export type CommandName<C = AnyCommands> = keyof C & string;
/** Typed input of command `N`. */
export type Input<C, N extends keyof C & string> = C[N] extends { input: infer I } ? I : never;
/** Typed output of command `N`. */
export type Output<C, N extends keyof C & string> = C[N] extends { output: infer O } ? O : never;

/**
 * An op as it travels over the wire and is stored (`kit-oplog` `Op<RawPayload>` serialised). `payload` is
 * app-specific; `seal` is present only on server-minted sealed ops.
 */
export interface OpWire {
  id: string;
  device: string;
  hlc: string;
  recorded_at: number;
  occurred_at: number;
  tz_offset_min: number;
  local_date: string;
  kind: string;
  payload?: unknown;
  v?: number;
  /** Hash-chain link of a server-minted sealed op. */
  seal?: { seq: number; prev_hash: string; hash: string } | null;
}
