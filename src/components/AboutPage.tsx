import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  CheckCircle2,
  CloudDownload,
  Download,
  ExternalLink,
  Github,
  Heart,
  RefreshCw,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { getText } from "../i18n";
import type { AppConfig } from "../types";
import { MoebyteBadge, MoeFlyoutIcon, MoeFlyoutWordmark } from "./BrandLogos";

interface RuntimeInfo {
  version: string;
  configPath: string;
  isPortable: boolean;
}

interface ReleaseAsset {
  name: string;
  browser_download_url: string;
}

interface UpdateInstallResult {
  launched: boolean;
  verifiedSha256: string;
  savedPath: string;
  message: string;
}

interface UpdateResult {
  status: "idle" | "checking" | "up_to_date" | "available" | "installing" | "installed" | "error";
  latestVersion?: string;
  releaseUrl?: string;
  notes?: string;
  assetName?: string;
  assetUrl?: string;
  sha256Url?: string;
  message?: string;
}

interface Props {
  config: AppConfig;
  onUpdate: (patch: Partial<AppConfig>) => Promise<void>;
  autoCheckToken?: number;
  justUpdated?: boolean;
}

function compareSemver(a: string, b: string): number {
  const pa = a
    .replace(/^v/i, "")
    .split(".")
    .map((n) => parseInt(n, 10) || 0);
  const pb = b
    .replace(/^v/i, "")
    .split(".")
    .map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length, 3); i++) {
    const va = pa[i] ?? 0;
    const vb = pb[i] ?? 0;
    if (va !== vb) return va > vb ? 1 : -1;
  }
  return 0;
}

export const AboutPage: React.FC<Props> = ({
  config,
  onUpdate,
  autoCheckToken = 0,
  justUpdated = false,
}) => {
  const lang = config.language;
  const t = getText(lang);
  const [runtime, setRuntime] = useState<RuntimeInfo | null>(null);
  const [repoDraft, setRepoDraft] = useState(
    config.updateRepo || "Moebyte/MoeFlyout",
  );
  const [mirrorDraft, setMirrorDraft] = useState(config.updateMirror || "");
  const [updateState, setUpdateState] = useState<UpdateResult>({
    status: "idle",
  });
  const lastCheckedTokenRef = useRef(0);

  useEffect(() => {
    setRepoDraft(config.updateRepo || "Moebyte/MoeFlyout");
  }, [config.updateRepo]);

  useEffect(() => {
    setMirrorDraft(config.updateMirror || "");
  }, [config.updateMirror]);

  useEffect(() => {
    invoke<RuntimeInfo>("get_runtime_info")
      .then(setRuntime)
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (
      autoCheckToken > 0 &&
      runtime &&
      lastCheckedTokenRef.current !== autoCheckToken
    ) {
      lastCheckedTokenRef.current = autoCheckToken;
      void handleCheckUpdate();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoCheckToken, runtime]);

  const currentVersion = runtime?.version || "0.3.4";
  const repoSlug = (config.updateRepo || "Moebyte/MoeFlyout").trim();

  const openUrl = (url: string) => {
    invoke("open_external_url", { url }).catch(console.error);
  };

  const handleSaveRepo = () => {
    const cleaned = repoDraft
      .trim()
      .replace(/^https?:\/\/github\.com\//i, "")
      .replace(/\/+$/, "");
    const cleanedMirror = mirrorDraft.trim().replace(/\/+$/, "");
    void onUpdate({
      updateRepo: cleaned || "Moebyte/MoeFlyout",
      updateMirror: cleanedMirror,
    });
  };

  const handleCheckUpdate = async () => {
    const targetRepo = (repoDraft.trim() || repoSlug)
      .replace(/^https?:\/\/github\.com\//i, "")
      .replace(/\/+$/, "");
    if (!targetRepo.includes("/")) {
      setUpdateState({
        status: "error",
        message:
          lang === "zh"
            ? "仓库格式应为 用户名/仓库名（例如 Moebyte/MoeFlyout）"
            : "Repository must be in owner/repo format (e.g. Moebyte/MoeFlyout)",
      });
      return;
    }

    setUpdateState({ status: "checking" });
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 8000);

    try {
      const resp = await fetch(
        `https://api.github.com/repos/${targetRepo}/releases/latest`,
        {
          headers: { Accept: "application/vnd.github+json" },
          signal: controller.signal,
        },
      );
      clearTimeout(timer);

      if (resp.status === 404) {
        setUpdateState({
          status: "error",
          message:
            lang === "zh"
              ? `尚未在 GitHub (${targetRepo}) 检测到已发布的 Release 版本`
              : `No published GitHub Release found for ${targetRepo}`,
        });
        return;
      }
      if (!resp.ok) {
        setUpdateState({
          status: "error",
          message:
            lang === "zh"
              ? `检查更新失败（HTTP ${resp.status}），请稍后重试`
              : `Update check failed (HTTP ${resp.status})`,
        });
        return;
      }

      const data = (await resp.json()) as {
        tag_name?: string;
        html_url?: string;
        body?: string;
        assets?: ReleaseAsset[];
      };
      const latest = (data.tag_name || "").trim();
      if (!latest) {
        setUpdateState({
          status: "error",
          message:
            lang === "zh" ? "未解析到有效版本号" : "No valid version tag found",
        });
        return;
      }

      if (compareSemver(latest, currentVersion) > 0) {
        const assets = data.assets || [];
        const isPortable = runtime?.isPortable ?? false;
        const matched = assets.find((a) =>
          isPortable
            ? a.name.toLowerCase().endsWith(".zip")
            : a.name.toLowerCase().endsWith("-setup.exe"),
        );
        const sums = assets.find(
          (a) => a.name.toLowerCase() === "sha256sums.txt",
        );

        setUpdateState({
          status: "available",
          latestVersion: latest,
          releaseUrl:
            data.html_url || `https://github.com/${targetRepo}/releases/latest`,
          notes: (data.body || "").slice(0, 320),
          assetName: matched?.name,
          assetUrl: matched?.browser_download_url,
          sha256Url: sums?.browser_download_url,
        });
      } else {
        setUpdateState({
          status: "up_to_date",
          latestVersion: latest,
          message: t.about.upToDate(currentVersion),
        });
      }
    } catch {
      clearTimeout(timer);
      setUpdateState({
        status: "error",
        message:
          lang === "zh"
            ? "连接 GitHub 超时或网络不可达，请检查网络/代理设置"
            : "Unable to reach GitHub. Please check your network or proxy.",
      });
    }
  };

  const handleOneClickUpdate = async () => {
    if (!updateState.assetUrl || !updateState.assetName) return;
    const prev = { ...updateState };
    setUpdateState({ ...prev, status: "installing" });
    try {
      const cleanedMirror = mirrorDraft.trim().replace(/\/+$/, "");
      if (cleanedMirror !== (config.updateMirror || "").trim()) {
        await onUpdate({ updateMirror: cleanedMirror });
      }
      const res = await invoke<UpdateInstallResult>(
        "download_and_install_update",
        {
          assetUrl: updateState.assetUrl,
          sha256sumsUrl: updateState.sha256Url ?? null,
          assetName: updateState.assetName,
          isPortable: runtime?.isPortable ?? false,
          mirrorPrefix: cleanedMirror || null,
        },
      );
      setUpdateState({
        ...prev,
        status: "installed",
        message:
          lang === "zh"
            ? `SHA-256 校验通过 (${res.verifiedSha256.slice(0, 12)}…)，即将自动关闭并升级重启，请稍候...`
            : res.message,
      });
    } catch (err) {
      setUpdateState({
        ...prev,
        status: "error",
        message: String(err),
      });
    }
  };

  return (
    <div className="space-y-5">
      {/* Product Hero Card */}
      <div className="rounded-2xl border border-slate-200/80 bg-white p-6 shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-4">
            <MoeFlyoutIcon className="h-14 w-14 shrink-0 drop-shadow-sm" />
            <div>
              <div className="flex items-center gap-2.5">
                <MoeFlyoutWordmark className="text-2xl" />
                <span className="rounded-full bg-[#2563EB]/10 px-2.5 py-0.5 font-mono text-xs font-semibold text-[#2563EB] dark:bg-blue-500/20 dark:text-blue-300">
                  v{currentVersion}
                </span>
                {runtime && (
                  <span className="rounded-full border border-slate-200 bg-slate-50 px-2.5 py-0.5 text-[11px] text-slate-600 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300">
                    {runtime.isPortable ? t.portableMode : t.installedMode}
                  </span>
                )}
              </div>
              <p className="mt-1 text-xs text-slate-600 dark:text-slate-400">
                {t.about.tagline}
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => openUrl(`https://github.com/${repoSlug}`)}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-slate-50 px-3.5 py-2 text-xs font-medium text-slate-700 transition hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
          >
            <Github className="h-4 w-4" />
            <span>{t.about.homepage}</span>
            <ExternalLink className="h-3 w-3 opacity-60" />
          </button>
        </div>

        {/* Publisher Strip */}
        <div className="mt-5 flex flex-wrap items-center justify-between gap-4 rounded-xl border border-blue-500/15 bg-gradient-to-r from-blue-50/80 via-cyan-50/40 to-transparent px-4 py-3.5 dark:border-blue-500/20 dark:from-blue-950/40 dark:via-slate-900/40 dark:to-transparent">
          <div className="flex items-center gap-3.5">
            <MoebyteBadge />
            <div className="h-6 w-px bg-slate-200 dark:bg-slate-700" />
            <div>
              <div className="text-xs font-semibold text-slate-800 dark:text-slate-200">
                {t.about.publisherTitle}
              </div>
              <div className="text-[11px] text-slate-500 dark:text-slate-400">
                {t.about.publisherSub}
              </div>
            </div>
          </div>
          <span className="inline-flex items-center gap-1.5 rounded-lg bg-white/90 px-2.5 py-1 text-[11px] font-medium text-[#2563EB] shadow-2xs ring-1 ring-blue-500/15 dark:bg-slate-900/90 dark:text-blue-300">
            <ShieldCheck className="h-3.5 w-3.5" />
            Rust + Direct2D + Tauri v2
          </span>
        </div>
      </div>

      {/* Online Update Card */}
      <div className="space-y-4 rounded-2xl border border-slate-200/80 bg-white p-5 shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="flex items-center gap-2 text-sm font-medium text-slate-900 dark:text-slate-100">
              <CloudDownload className="h-4 w-4 text-[#2563EB] dark:text-blue-400" />
              <span>{t.about.updateTitle}</span>
            </div>
            <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              {t.about.updateDesc}
            </p>
          </div>
          <button
            type="button"
            onClick={handleCheckUpdate}
            disabled={
              updateState.status === "checking" ||
              updateState.status === "installing"
            }
            className="inline-flex items-center gap-1.5 rounded-xl bg-[#2563EB] px-4 py-2 text-xs font-medium text-white shadow-xs transition hover:bg-blue-700 disabled:opacity-60 cursor-pointer"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${updateState.status === "checking" ? "animate-spin" : ""}`}
            />
            <span>
              {updateState.status === "checking"
                ? t.about.checking
                : t.about.checkBtn}
            </span>
          </button>
        </div>

        {justUpdated && updateState.status === "idle" && (
          <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-50/70 px-3.5 py-2.5 text-xs font-medium text-emerald-700 dark:bg-emerald-500/10 dark:text-emerald-300">
            <CheckCircle2 className="h-4 w-4 shrink-0" />
            <span>
              {lang === "zh"
                ? `已成功无缝升级至 v${currentVersion}！`
                : `Successfully updated to v${currentVersion}!`}
            </span>
          </div>
        )}

        {(updateState.status === "up_to_date" ||
          updateState.status === "installed") && (
          <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-50/70 px-3.5 py-2.5 text-xs text-emerald-700 dark:bg-emerald-500/10 dark:text-emerald-300">
            <CheckCircle2 className="h-4 w-4 shrink-0" />
            <span>{updateState.message}</span>
          </div>
        )}

        {(updateState.status === "available" ||
          updateState.status === "installing") && (
          <div className="space-y-2.5 rounded-xl border border-blue-500/30 bg-blue-50/70 p-3.5 dark:bg-blue-500/10">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-xs font-semibold text-[#2563EB] dark:text-blue-300">
                <Sparkles className="h-4 w-4" />
                <span>{t.about.foundNew(updateState.latestVersion || "")}</span>
              </div>
              <div className="flex items-center gap-2">
                {updateState.assetUrl && (
                  <button
                    type="button"
                    disabled={updateState.status === "installing"}
                    onClick={() => void handleOneClickUpdate()}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-[#2563EB] px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-60 cursor-pointer"
                  >
                    <Download className="h-3.5 w-3.5" />
                    <span>
                      {updateState.status === "installing"
                        ? t.about.downloading
                        : runtime?.isPortable
                          ? t.about.oneClickPortable
                          : t.about.oneClickInstall}
                    </span>
                  </button>
                )}
                {updateState.releaseUrl && (
                  <button
                    type="button"
                    onClick={() => openUrl(updateState.releaseUrl!)}
                    className="inline-flex items-center gap-1 rounded-lg border border-blue-500/30 bg-white px-2.5 py-1.5 text-xs font-medium text-[#2563EB] hover:bg-blue-50 cursor-pointer dark:bg-slate-900 dark:text-blue-300"
                  >
                    <span>{t.about.goDownload}</span>
                    <ExternalLink className="h-3 w-3" />
                  </button>
                )}
              </div>
            </div>
            {updateState.notes && (
              <p className="whitespace-pre-wrap text-[11px] leading-relaxed text-slate-600 dark:text-slate-300">
                {updateState.notes}
              </p>
            )}
          </div>
        )}

        {updateState.status === "error" && (
          <div className="rounded-xl border border-amber-500/30 bg-amber-50/70 px-3.5 py-2.5 text-xs text-amber-800 dark:bg-amber-500/10 dark:text-amber-300">
            {updateState.message}
          </div>
        )}

        <div className="space-y-2 border-t border-slate-100 pt-3 dark:border-slate-800">
          <div className="flex flex-wrap items-center gap-2">
            <span className="w-16 shrink-0 text-xs text-slate-500 dark:text-slate-400">
              {t.about.repoLabel}
            </span>
            <input
              type="text"
              value={repoDraft}
              onChange={(e) => setRepoDraft(e.target.value)}
              placeholder="owner/repo (Moebyte/MoeFlyout)"
              className="min-w-[200px] flex-1 rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1 font-mono text-xs text-slate-800 outline-none focus:border-[#2563EB] dark:border-slate-700 dark:bg-slate-950 dark:text-slate-200"
            />
            <button
              type="button"
              onClick={handleSaveRepo}
              className="rounded-lg border border-slate-200 bg-white px-3 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
            >
              {t.about.saveRepo}
            </button>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="w-16 shrink-0 text-xs text-slate-500 dark:text-slate-400">
              {t.about.mirrorLabel}
            </span>
            <input
              type="text"
              value={mirrorDraft}
              onChange={(e) => setMirrorDraft(e.target.value)}
              placeholder={t.about.mirrorPlaceholder}
              className="min-w-[200px] flex-1 rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1 font-mono text-xs text-slate-800 outline-none focus:border-[#2563EB] dark:border-slate-700 dark:bg-slate-950 dark:text-slate-200"
            />
          </div>
        </div>
      </div>

      {/* Credits & License */}
      <div className="rounded-2xl border border-slate-200/80 bg-white p-5 shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
        <div className="flex items-center gap-2 text-sm font-medium text-slate-800 dark:text-slate-200">
          <Heart className="h-4 w-4 text-rose-500" />
          <span>{t.about.creditsTitle}</span>
        </div>
        <p className="mt-2 text-xs leading-relaxed text-slate-600 dark:text-slate-400">
          {t.about.creditsBody1}
          <button
            type="button"
            onClick={() => openUrl("https://github.com/unchihugo/FluentFlyout")}
            className="font-medium text-[#2563EB] underline-offset-2 hover:underline cursor-pointer dark:text-blue-400"
          >
            unchihugo/FluentFlyout
          </button>
          {t.about.creditsBody2}
        </p>
        <p className="mt-2 text-[11px] text-slate-400 dark:text-slate-500">
          {t.about.tip}
        </p>
      </div>
    </div>
  );
};
