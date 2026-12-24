import { api, errorText } from "./api";
import { playUrl } from "./codes";
import { ui } from "./stores/ui.svelte";

/** Opens a work in DLsite Play, in the system browser. */
export function openPlay(code: string) {
  api.openLink(playUrl(code)).catch((e) => ui.toast(errorText(e), "error"));
}
