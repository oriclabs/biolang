import type { BioLangSource } from "./session.js";

/** A job for a SOMER service, from `SomerExecutor.run()`. Only the source is required. */
export interface SomerRunOptions {
  /** The job name shown by the service; "BioLang JavaScript job" by default. */
  name?: string;
  /** The file the job runs; "main.bl" by default. */
  entrypoint?: string;
  /** More BioLang files the entry point imports, by path. */
  sourceFiles?: Array<{ path: string; content: string }>;
  /** Input files to upload before the job starts; none may be empty. */
  inputs?: Array<{
    path: string;
    data: string | Blob | File | ArrayBuffer | ArrayBufferView | Uint8Array;
    sha256?: string;
  }>;
  /** The size of each upload, in bytes; 4 MiB by default. */
  chunkSize?: number;
  /** Environment variables for the job. */
  environment?: Record<string, string>;
  /** Its priority on the service; higher runs sooner. */
  priority?: number;
  /** Labels for finding the job later. */
  tags?: Record<string, string>;
  /** The jobs that must finish first, by id. */
  dependsOn?: string[];
  /** How often, and how long apart, to try again after a failure. */
  retryPolicy?: { maxAttempts?: number; backoffSeconds?: number };
  /** How many days the service keeps the results. */
  retentionDays?: number;
  /** The BioLang version to run, such as "1.9.0"; the service default otherwise. */
  runtimeVersion?: string;
  /** What the job needs: a named profile, or CPUs, memory and GPUs. */
  resources?: { profile?: string; cpu?: number; memoryGb?: number; gpu?: number };
}

/** A job submitted to a SOMER service: its state, events and results. */
export class SomerRun {
  /** The job id. */
  readonly id: string;
  /** The status when last read, such as queued, running or succeeded. */
  readonly status: string;
  /** Reads the job again from the service, and returns it. */
  refresh(): Promise<unknown>;
  /** Waits for the job to finish, calling onUpdate as it changes; returns the finished job. */
  wait(options?: { onUpdate?: (job: unknown) => void; signal?: AbortSignal; intervalMs?: number }): Promise<unknown>;
  /** Streams the events of the job to onEvent until it ends or signal aborts. */
  events(onEvent: (event: unknown) => void, signal?: AbortSignal): Promise<void>;
  /** Asks the service to stop the job. */
  cancel(): Promise<unknown>;
  /** Runs a failed or stopped job again. */
  retry(): Promise<unknown>;
  /** The files the job wrote. */
  artifacts(): Promise<unknown[]>;
  /** The bytes of one file the job wrote, as artifacts() lists it. */
  download(artifact: unknown): Promise<Uint8Array>;
}

/**
 * Runs BioLang code on a SOMER service, away from the page or process; from
 * `BioLangSession.connectSomer()`.
 *
 * ```ts
 * const somer = await bl.connectSomer({ baseUrl: "https://somer.example.org", token });
 * const job = await somer.run("mean([1, 2, 3])", { name: "check" });
 * await job.wait();
 * ```
 */
export class SomerExecutor {
  /** Wraps a SOMER client. */
  constructor(client: unknown);
  /** What the service is and what it supports. */
  serviceInfo(): Promise<unknown>;
  /** The resource profiles the service offers. */
  resourceProfiles(): Promise<unknown[]>;
  /**
   * Submits the code as a job, uploads the inputs, and returns the job
   * without waiting for it.
   *
   * @throws TypeError for an input without a path, with no data, or with data of another type.
   */
  run(source: BioLangSource, options?: SomerRunOptions): Promise<SomerRun>;
}
