/** Snackbar queue. One visible at a time; the next one appears after the previous leaves. */
export interface ToastOptions {
  message: string;
  actionLabel?: string;
  onaction?: () => void;
  /** ms. Default 4000, 10000 with an action (so Undo is reachable). 0 = sticky. */
  duration?: number;
  closable?: boolean;
}
export interface ToastItem extends Required<Pick<ToastOptions, 'message'>>, ToastOptions {
  id: number;
}

class ToastQueue {
  queue = $state<ToastItem[]>([]);
  private n = 0;
  get current(): ToastItem | undefined {
    return this.queue[0];
  }
  push(o: ToastOptions): number {
    const id = ++this.n;
    this.queue.push({ ...o, id, duration: o.duration ?? (o.actionLabel ? 10000 : 4000) });
    return id;
  }
  dismiss(id?: number): void {
    if (id === undefined || this.queue[0]?.id === id) this.queue.shift();
    else this.queue = this.queue.filter((t) => t.id !== id);
  }
  clear(): void {
    this.queue = [];
  }
}

export const toasts = new ToastQueue();
export const toast = (o: ToastOptions | string): number =>
  toasts.push(typeof o === 'string' ? { message: o } : o);
