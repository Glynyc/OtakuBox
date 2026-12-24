import type { BookInfo, WorkDetail } from "../types";

/** The work open in the reader, which covers the whole window. */
class ReaderStore {
  open = $state.raw<{ work: WorkDetail; book: BookInfo; page: number } | null>(null);

  /** Opens the chosen version. */
  show(work: WorkDetail, book: BookInfo, page: number) {
    this.open = { work, book, page };
  }

  close() {
    this.open = null;
  }
}

export const reader = new ReaderStore();
