import { AppError } from '@/lib/bridge';
import type { FfError } from '@/bindings/FfError';
import type { ApiHistoryOutcome } from '@/bindings/ApiHistoryOutcome';

export const outcomes = {
  notSent: 'Not sent',
  uncertain: 'May have been applied',
  noAnswer: 'No answer',
  answered: 'Answered',
  incomplete: 'Answered · incomplete body',
};
export type Outcome = ApiHistoryOutcome;
export type Failure = { failure: FfError; outcome: Exclude<Outcome, 'answered'>; status: number | null };
export class SendError extends AppError {
  constructor(readonly receipt: Failure) {
    super(receipt.failure);
  }
}
export function interrupted(method: string, error: unknown): { outcome: Outcome; status?: number } {
  if (error instanceof SendError) return { outcome: error.receipt.outcome, status: error.receipt.status ?? undefined };
  // If the bridge itself failed we cannot assume a write was never dispatched.
  return { outcome: ['POST', 'PUT', 'PATCH', 'DELETE'].includes(method) ? 'uncertain' : 'noAnswer' };
}
