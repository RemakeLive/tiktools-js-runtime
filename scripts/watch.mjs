// Bound release monitoring even when GitHub has not assigned a runner.
import { execFileSync } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';

const id = process.argv[2];
if (!/^\d+$/.test(id ?? '')) throw new Error('Usage: node scripts/watch.mjs RUN_ID');
const repo = 'RemakeLive/tiktools-js-runtime';
const budget = 15 * 60_000;
let deadline = Date.now() + budget;
let failures = 0;
let previous;
while (Date.now() < deadline) {
  let run;
  try {
    run = JSON.parse(execFileSync('gh', ['api', `repos/${repo}/actions/runs/${id}`], {
      encoding: 'utf8',
      timeout: Math.max(1, Math.min(15_000, deadline - Date.now())),
      killSignal: 'SIGKILL',
    }));
  } catch (error) {
    if (++failures > 2 || error.code === 'ENOENT') throw error;
    await sleep(Math.min(5_000 * failures, Math.max(0, deadline - Date.now())));
    continue;
  }
  failures = 0;
  if (run.status === 'completed') {
    console.log(run.conclusion, run.html_url);
    process.exit(run.conclusion === 'success' ? 0 : 1);
  }
  // A manual rerun has a fresh start time. Never extend the local deadline.
  const start = Date.parse(run.run_attempt > 1 ? run.run_started_at : run.created_at);
  if (Number.isFinite(start)) deadline = Math.min(deadline, start + budget);
  if (previous !== run.status) console.log(run.status, run.html_url);
  previous = run.status;
  await sleep(Math.min(30_000, Math.max(0, deadline - Date.now())));
}
console.error(`Wait expired. Check https://github.com/${repo}/actions/runs/${id} before publishing. The run was not cancelled.`);
process.exitCode = 124;
