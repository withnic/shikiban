import type { SetupCheckReport } from "./api";
import { dialogText } from "./dialog";

export interface Versions {
  shikiban: string;
  setup?: SetupCheckReport | undefined;
}

function reifuLabel(setup?: SetupCheckReport): string {
  if (setup?.reifu_version) {
    return `reifu v${setup.reifu_version}${setup.reifu_update_required ? "（更新が必要）" : ""}`;
  }
  const item = setup?.items.find(({ id }) => id === "reifu");
  return item?.status === "missing" ? "reifu 未導入" : "";
}

export function renderSidebarVersions(version: string, setup?: SetupCheckReport): void {
  const app = document.getElementById("shikiban-version");
  const reifu = document.getElementById("reifu-version");
  if (version) {
    document.title = `shikiban v${version}`;
    if (app) app.textContent = `v${version}`;
  }
  if (reifu) {
    reifu.textContent = reifuLabel(setup);
    reifu.hidden = !reifu.textContent;
    reifu.classList.toggle("version-warning", setup?.reifu_update_required === true);
  }
}

export function renderVersionDetails({ shikiban, setup }: Versions): HTMLFieldSetElement {
  const section = document.createElement("fieldset");
  section.className = "version-details";
  section.append(dialogText("legend", "バージョン"));
  if (shikiban) section.append(dialogText("p", `shikiban v${shikiban}`));
  const label = reifuLabel(setup);
  if (label) section.append(dialogText("p", label));
  const path = setup?.items.find(({ id }) => id === "reifu")?.path;
  if (path) section.append(dialogText("p", path));
  return section;
}
