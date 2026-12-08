export type JsonValue = null | boolean | number | string | JsonValue[] | {[key: string]: JsonValue};
export interface BranchStateSettings {binary:string; projectDir:string; config?:string; timeoutMs?:number}
export interface RequestOptions {signal?:AbortSignal}
export interface MigrationRehearsalOptions extends RequestOptions {resource:string; script:string}
export interface SnapshotOptions extends RequestOptions {branch?:string; allowNonAtomic?:boolean}
export type BranchOptions = RequestOptions & {allowNonAtomic?:boolean} & ({from?:string; snapshot?:never} | {snapshot?:string; from?:never});
export interface CheckoutOptions extends RequestOptions {dryRun?:boolean}
export interface BranchStateError extends Error {
  readonly name:'BranchStateError';
  readonly code:'cli_failed'|'cancelled'|'result_too_large'|'timeout'|'unavailable'|'invalid_result'|'config_scope'|'input_scope';
  readonly exitCode:number|null;
}
export const BranchStateError: {new(code:BranchStateError['code'], message:string, exitCode?:number|null):BranchStateError};
export class BranchState {
  constructor(settings:BranchStateSettings);
  init(options?:RequestOptions):Promise<JsonValue>;
  status(options?:RequestOptions):Promise<JsonValue>;
  doctor(options?:RequestOptions):Promise<JsonValue>;
  verifyProject(options?:RequestOptions):Promise<JsonValue>;
  verifyMetadataBackup(file:string, options?:RequestOptions):Promise<JsonValue>;
  previewMetadataRestore(file:string, options?:RequestOptions):Promise<JsonValue>;
  discover(options?:RequestOptions):Promise<JsonValue>;
  validateConfig(options?:RequestOptions):Promise<JsonValue>;
  listBranches(options?:RequestOptions):Promise<JsonValue>;
  inspectBranch(name:string,options?:RequestOptions):Promise<JsonValue>;
  listSnapshots(options?:RequestOptions):Promise<JsonValue>;
  inspectSnapshot(name:string,options?:RequestOptions):Promise<JsonValue>;
  verifySnapshot(name:string,options?:RequestOptions):Promise<JsonValue>;
  diff(before:string,after:string,options?:RequestOptions):Promise<JsonValue>;
  mergePreview(base:string,left:string,right:string,options?:RequestOptions):Promise<JsonValue>;
  storageStatus(options?:RequestOptions):Promise<JsonValue>;
  gcPreview(options?:RequestOptions):Promise<JsonValue>;
  recoveryStatus(options?:RequestOptions):Promise<JsonValue>;
  recoveryInventory(options?:RequestOptions):Promise<JsonValue>;
  rehearseMigration(snapshot:string, options:MigrationRehearsalOptions):Promise<JsonValue>;
  createSnapshot(name:string,options?:SnapshotOptions):Promise<JsonValue>;
  createBranch(name:string,options?:BranchOptions):Promise<JsonValue>;
  restoreToNewBranch(snapshot:string,name:string,options?:RequestOptions):Promise<JsonValue>;
  checkout(name:string,options?:CheckoutOptions):Promise<JsonValue>;
}
