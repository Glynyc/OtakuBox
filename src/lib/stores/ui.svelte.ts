export type Page = "library" | "stats" | "add" | "settings";

interface Toast {
  id: number;
  text: string;
  kind: "info" | "error";
}

class Ui {
  page = $state<Page>("library");
  toasts = $state<Toast[]>([]);
  #next = 0;

  toast(text: string, kind: Toast["kind"] = "info", ms?: number) {
    const id = ++this.#next;
    this.toasts = [...this.toasts, { id, text, kind }];
    setTimeout(() => this.dismiss(id), ms ?? (kind === "error" ? 7000 : 3500));
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }
}

export const ui = new Ui();
