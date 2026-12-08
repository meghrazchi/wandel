import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  Check,
  Copy,
  Download,
  ImagePlus,
  Layers,
  QrCode,
  ScanLine,
  X,
} from "lucide-react";

interface QrModalProps {
  onClose: () => void;
}

type StudioTab = "generate" | "scan" | "batch";
type PayloadMode = "url" | "wifi" | "vcard" | "email" | "phone" | "calendar";
type QrModuleStyle = "square" | "rounded" | "dots" | "diamond";
type QrEyeStyle = "square" | "rounded" | "circle";
type QrErrorCorrection = "low" | "medium" | "quartile" | "high";

interface QrOptionsPayload {
  darkHex: string;
  lightHex: string;
  gradientHex: string | null;
  eyeHex: string | null;
  transparentBg: boolean;
  moduleStyle: QrModuleStyle;
  eyeStyle: QrEyeStyle;
  ecLevel: QrErrorCorrection;
  marginModules: number;
  logoPath: string | null;
  logoScalePercent: number;
  frameLabel: string | null;
}

interface DecodedQr {
  content: string;
  kind: string;
}

export function QrModal({ onClose }: QrModalProps) {
  const [tab, setTab] = useState<StudioTab>("generate");
  const [payloadMode, setPayloadMode] = useState<PayloadMode>("url");

  // Payload fields
  const [rawContent, setRawContent] = useState("https://github.com/meghrazchi/wandel");
  const [wifiSsid, setWifiSsid] = useState("");
  const [wifiPass, setWifiPass] = useState("");
  const [wifiSec, setWifiSec] = useState<"WPA" | "WEP" | "nopass">("WPA");
  const [wifiHidden, setWifiHidden] = useState(false);

  const [vcName, setVcName] = useState("");
  const [vcOrg, setVcOrg] = useState("");
  const [vcPhone, setVcPhone] = useState("");
  const [vcEmail, setVcEmail] = useState("");
  const [vcUrl, setVcUrl] = useState("");

  const [emailTo, setEmailTo] = useState("");
  const [emailSubj, setEmailSubj] = useState("");
  const [emailBody, setEmailBody] = useState("");

  const [phoneNum, setPhoneNum] = useState("");
  const [smsMsg, setSmsMsg] = useState("");

  const [calTitle, setCalTitle] = useState("");
  const [calStart, setCalStart] = useState("20261210T100000Z");
  const [calEnd, setCalEnd] = useState("20261210T110000Z");
  const [calLoc, setCalLoc] = useState("");

  // Designer options
  const [darkHex, setDarkHex] = useState("#111827");
  const [lightHex, setLightHex] = useState("#ffffff");
  const [useGradient, setUseGradient] = useState(false);
  const [gradientHex, setGradientHex] = useState("#6366f1");
  const [useEyeColor, setUseEyeColor] = useState(false);
  const [eyeHex, setEyeHex] = useState("#4f46e5");
  const [transparentBg, setTransparentBg] = useState(false);
  const [moduleStyle, setModuleStyle] = useState<QrModuleStyle>("rounded");
  const [eyeStyle, setEyeStyle] = useState<QrEyeStyle>("rounded");
  const [ecLevel, setEcLevel] = useState<QrErrorCorrection>("medium");
  const [marginModules, setMarginModules] = useState(3);
  const [logoPath, setLogoPath] = useState<string | null>(null);
  const [logoScalePercent, setLogoScalePercent] = useState(20);
  const [frameLabel, setFrameLabel] = useState("");
  const [exportSize, setExportSize] = useState<number>(1024);

  const [svg, setSvg] = useState<string>("");
  const [status, setStatus] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  // Scan tab state
  const [scanPath, setScanPath] = useState<string | null>(null);
  const [decodedList, setDecodedList] = useState<DecodedQr[]>([]);
  const [scanning, setScanning] = useState(false);

  // Batch CSV tab state
  const [batchText, setBatchText] = useState(
    "table_01,https://example.com/menu?t=1\ntable_02,https://example.com/menu?t=2\ntable_03,https://example.com/menu?t=3"
  );
  const [batchFormat, setBatchFormat] = useState<"png" | "svg" | "webp" | "pdf">("png");
  const [sheetGrid, setSheetGrid] = useState<"2x3" | "3x4" | "4x5">("3x4");

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const effectiveContent = useMemo(() => {
    switch (payloadMode) {
      case "url":
        return rawContent.trim();
      case "wifi": {
        if (!wifiSsid.trim()) return "";
        const esc = (s: string) => s.replace(/([\\;,:"])/g, "\\$1");
        return `WIFI:T:${wifiSec};S:${esc(wifiSsid.trim())};P:${esc(wifiPass)};H:${wifiHidden ? "true" : "false"};;`;
      }
      case "vcard": {
        if (!vcName.trim() && !vcPhone.trim() && !vcEmail.trim()) return "";
        const lines = ["BEGIN:VCARD", "VERSION:3.0"];
        if (vcName.trim()) lines.push(`FN:${vcName.trim()}`);
        if (vcOrg.trim()) lines.push(`ORG:${vcOrg.trim()}`);
        if (vcPhone.trim()) lines.push(`TEL:${vcPhone.trim()}`);
        if (vcEmail.trim()) lines.push(`EMAIL:${vcEmail.trim()}`);
        if (vcUrl.trim()) lines.push(`URL:${vcUrl.trim()}`);
        lines.push("END:VCARD");
        return lines.join("\n");
      }
      case "email": {
        if (!emailTo.trim()) return "";
        const params = new URLSearchParams();
        if (emailSubj.trim()) params.set("subject", emailSubj.trim());
        if (emailBody.trim()) params.set("body", emailBody.trim());
        const q = params.toString();
        return `mailto:${emailTo.trim()}${q ? `?${q}` : ""}`;
      }
      case "phone": {
        if (!phoneNum.trim()) return "";
        return smsMsg.trim()
          ? `SMSTO:${phoneNum.trim()}:${smsMsg.trim()}`
          : `tel:${phoneNum.trim()}`;
      }
      case "calendar": {
        if (!calTitle.trim()) return "";
        const lines = [
          "BEGIN:VEVENT",
          `SUMMARY:${calTitle.trim()}`,
          `DTSTART:${calStart.trim()}`,
          `DTEND:${calEnd.trim()}`,
        ];
        if (calLoc.trim()) lines.push(`LOCATION:${calLoc.trim()}`);
        lines.push("END:VEVENT");
        return lines.join("\n");
      }
    }
  }, [
    payloadMode,
    rawContent,
    wifiSsid,
    wifiPass,
    wifiSec,
    wifiHidden,
    vcName,
    vcOrg,
    vcPhone,
    vcEmail,
    vcUrl,
    emailTo,
    emailSubj,
    emailBody,
    phoneNum,
    smsMsg,
    calTitle,
    calStart,
    calEnd,
    calLoc,
  ]);

  const qrOptions: QrOptionsPayload = useMemo(
    () => ({
      darkHex,
      lightHex,
      gradientHex: useGradient ? gradientHex : null,
      eyeHex: useEyeColor ? eyeHex : null,
      transparentBg,
      moduleStyle,
      eyeStyle,
      ecLevel: logoPath ? "high" : ecLevel,
      marginModules,
      logoPath,
      logoScalePercent,
      frameLabel: frameLabel.trim() ? frameLabel.trim() : null,
    }),
    [
      darkHex,
      lightHex,
      useGradient,
      gradientHex,
      useEyeColor,
      eyeHex,
      transparentBg,
      moduleStyle,
      eyeStyle,
      ecLevel,
      marginModules,
      logoPath,
      logoScalePercent,
      frameLabel,
    ]
  );

  useEffect(() => {
    if (tab !== "generate") return;
    if (!effectiveContent) {
      setSvg("");
      return;
    }
    let cancelled = false;
    invoke<string>("generate_styled_qr_svg", {
      content: effectiveContent,
      options: qrOptions,
    })
      .then((res) => {
        if (!cancelled) setSvg(res);
      })
      .catch(() => {
        if (!cancelled) setSvg("");
      });
    return () => {
      cancelled = true;
    };
  }, [tab, effectiveContent, qrOptions]);

  const applyPreset = (name: "classic" | "dots" | "indigo" | "dark" | "minimal") => {
    if (name === "classic") {
      setDarkHex("#111827");
      setLightHex("#ffffff");
      setUseGradient(false);
      setUseEyeColor(false);
      setTransparentBg(false);
      setModuleStyle("square");
      setEyeStyle("square");
      setFrameLabel("");
    } else if (name === "dots") {
      setDarkHex("#0f172a");
      setLightHex("#ffffff");
      setUseGradient(false);
      setUseEyeColor(true);
      setEyeHex("#4f46e5");
      setTransparentBg(false);
      setModuleStyle("dots");
      setEyeStyle("circle");
      setFrameLabel("SCAN ME");
    } else if (name === "indigo") {
      setDarkHex("#4f46e5");
      setLightHex("#ffffff");
      setUseGradient(true);
      setGradientHex("#ec4899");
      setUseEyeColor(false);
      setTransparentBg(false);
      setModuleStyle("rounded");
      setEyeStyle("rounded");
      setFrameLabel("SCAN ME");
    } else if (name === "dark") {
      setDarkHex("#f8fafc");
      setLightHex("#09090b");
      setUseGradient(false);
      setUseEyeColor(true);
      setEyeHex("#818cf8");
      setTransparentBg(false);
      setModuleStyle("rounded");
      setEyeStyle("rounded");
      setFrameLabel("");
    } else {
      setDarkHex("#18181b");
      setLightHex("#ffffff");
      setUseGradient(false);
      setUseEyeColor(false);
      setTransparentBg(true);
      setModuleStyle("diamond");
      setEyeStyle("rounded");
      setFrameLabel("");
    }
  };

  const handlePickLogo = async () => {
    const selected = await open({
      multiple: false,
      title: "Select Center Brand Logo",
      filters: [{ name: "Images", extensions: ["png", "svg", "jpg", "jpeg", "webp"] }],
    });
    if (typeof selected === "string") {
      setLogoPath(selected);
    }
  };

  const handleExport = async (ext: "svg" | "png" | "webp" | "pdf") => {
    if (!effectiveContent) return;
    const dest = await save({
      title: `Save QR Code (${ext.toUpperCase()})`,
      defaultPath: `wandel_qr.${ext}`,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
    if (!dest) return;
    try {
      const bytes = await invoke<number>("save_styled_qr", {
        content: effectiveContent,
        options: qrOptions,
        sizePx: exportSize,
        outputPath: dest,
      });
      setStatus(`Saved ${ext.toUpperCase()} (${(bytes / 1024).toFixed(1)} KB)`);
      await revealItemInDir(dest);
    } catch (err) {
      setStatus(`Error: ${String(err)}`);
    }
  };

  const handleCopySvg = async () => {
    if (!svg) return;
    try {
      await navigator.clipboard.writeText(svg);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      setStatus("Clipboard copy not permitted.");
    }
  };

  const handlePickScanImage = async () => {
    const selected = await open({
      multiple: false,
      title: "Select Image to Scan for QR Codes",
      filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "bmp", "tiff"] }],
    });
    if (typeof selected !== "string") return;
    setScanPath(selected);
    setScanning(true);
    setStatus(null);
    try {
      const found = await invoke<DecodedQr[]>("decode_qr_codes", { path: selected });
      setDecodedList(found);
      if (found.length === 0) {
        setStatus("No QR codes detected in this image.");
      }
    } catch (err) {
      setStatus(`Scan failed: ${String(err)}`);
      setDecodedList([]);
    } finally {
      setScanning(false);
    }
  };

  const handleRunBatch = async () => {
    const entries: [string, string][] = batchText
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l.length > 0 && !l.startsWith("#"))
      .map((line, i) => {
        const comma = line.indexOf(",");
        if (comma > 0) {
          return [line.slice(0, comma).trim(), line.slice(comma + 1).trim()];
        }
        return [`qr_${String(i + 1).padStart(3, "0")}`, line];
      });
    if (entries.length === 0) {
      setStatus("Enter at least one line to generate a batch.");
      return;
    }
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Select Output Folder for Batch QR Pack",
    });
    if (typeof dir !== "string") return;
    setStatus(`Generating ${entries.length} styled QR code(s)...`);
    try {
      const files = await invoke<string[]>("generate_qr_batch", {
        entries,
        options: qrOptions,
        sizePx: exportSize,
        format: batchFormat,
        outputDir: dir,
      });
      setStatus(`Generated ${files.length} ${batchFormat.toUpperCase()} QR code(s)!`);
      if (files[0]) await revealItemInDir(files[0]);
    } catch (err) {
      setStatus(`Batch failed: ${String(err)}`);
    }
  };

  const handleRunSheetPdf = async () => {
    const entries: [string, string][] = batchText
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l.length > 0 && !l.startsWith("#"))
      .map((line, i) => {
        const comma = line.indexOf(",");
        if (comma > 0) {
          return [line.slice(0, comma).trim(), line.slice(comma + 1).trim()];
        }
        return [`QR ${String(i + 1).padStart(2, "0")}`, line];
      });
    if (entries.length === 0) {
      setStatus("Enter at least one line to generate a printable QR sheet.");
      return;
    }
    const dest = await save({
      title: "Save Printable A4 QR Sticker Sheet (PDF)",
      defaultPath: "wandel_qr_sheet.pdf",
      filters: [{ name: "PDF Document", extensions: ["pdf"] }],
    });
    if (!dest) return;
    const [cols, rows] = sheetGrid.split("x").map(Number);
    setStatus(`Imposing ${entries.length} QR codes onto printable A4 sheet (${sheetGrid})...`);
    try {
      const [sheets, bytes] = await invoke<[number, number]>("generate_qr_sheet_pdf", {
        entries,
        options: qrOptions,
        cols,
        rows,
        outputPath: dest,
      });
      setStatus(
        `Saved ${sheets}-page A4 QR sheet (${entries.length} codes, ${(bytes / 1024).toFixed(0)} KB)!`
      );
      await revealItemInDir(dest);
    } catch (err) {
      setStatus(`QR sheet failed: ${String(err)}`);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-5 backdrop-blur-xs"
      onClick={onClose}
    >
      <div
        className="flex max-h-[90vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border border-zinc-200 bg-white shadow-2xl dark:border-zinc-800 dark:bg-zinc-950"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-3.5 dark:border-zinc-800">
          <div className="flex items-center gap-3">
            <div className="flex items-center gap-2">
              <QrCode className="h-4.5 w-4.5 text-indigo-500" />
              <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                Pro QR Code Studio
              </h3>
            </div>
            <div className="flex items-center gap-1 rounded-lg bg-zinc-100 p-0.5 text-[11px] dark:bg-zinc-900">
              {(
                [
                  ["generate", "Generate", QrCode],
                  ["scan", "Scan / Decode", ScanLine],
                  ["batch", "Batch CSV", Layers],
                ] as const
              ).map(([id, label, Icon]) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => {
                    setTab(id);
                    setStatus(null);
                  }}
                  className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition cursor-pointer ${
                    tab === id
                      ? "bg-white text-indigo-600 shadow-xs dark:bg-zinc-800 dark:text-indigo-300"
                      : "text-zinc-500 hover:text-zinc-800 dark:text-zinc-400"
                  }`}
                >
                  <Icon className="h-3 w-3" />
                  {label}
                </button>
              ))}
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-800 dark:hover:bg-zinc-800 cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        {tab === "generate" && (
          <div className="grid flex-1 grid-cols-1 gap-5 overflow-y-auto p-5 md:grid-cols-12">
            {/* Left Column: Payload + Designer Controls */}
            <div className="space-y-4 md:col-span-7">
              {/* Smart Payload Tabs */}
              <div className="space-y-2">
                <div className="flex flex-wrap gap-1">
                  {(
                    [
                      ["url", "URL / Text"],
                      ["wifi", "Wi-Fi"],
                      ["vcard", "vCard"],
                      ["email", "Email"],
                      ["phone", "Phone / SMS"],
                      ["calendar", "Calendar"],
                    ] as const
                  ).map(([m, label]) => (
                    <button
                      key={m}
                      type="button"
                      onClick={() => setPayloadMode(m)}
                      className={`rounded-lg border px-2.5 py-1 text-[11px] font-medium transition cursor-pointer ${
                        payloadMode === m
                          ? "border-indigo-500 bg-indigo-600 text-white"
                          : "border-zinc-200 bg-white text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>

                {payloadMode === "url" && (
                  <textarea
                    rows={2}
                    value={rawContent}
                    onChange={(e) => setRawContent(e.target.value)}
                    placeholder="Enter URL or text..."
                    className="w-full resize-none rounded-xl border border-zinc-200 bg-white px-3 py-2 text-xs text-zinc-900 outline-none focus:border-indigo-500 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-100"
                  />
                )}

                {payloadMode === "wifi" && (
                  <div className="grid grid-cols-2 gap-2 text-xs">
                    <input
                      type="text"
                      value={wifiSsid}
                      onChange={(e) => setWifiSsid(e.target.value)}
                      placeholder="Wi-Fi Network Name (SSID)"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="text"
                      value={wifiPass}
                      onChange={(e) => setWifiPass(e.target.value)}
                      placeholder="Password"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <select
                      value={wifiSec}
                      onChange={(e) => setWifiSec(e.target.value as "WPA" | "WEP" | "nopass")}
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    >
                      <option value="WPA">WPA / WPA2 / WPA3</option>
                      <option value="WEP">WEP</option>
                      <option value="nopass">Open (No Password)</option>
                    </select>
                    <label className="flex items-center gap-2 px-2 text-zinc-600 dark:text-zinc-300 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={wifiHidden}
                        onChange={(e) => setWifiHidden(e.target.checked)}
                        className="accent-indigo-600"
                      />
                      Hidden Network
                    </label>
                  </div>
                )}

                {payloadMode === "vcard" && (
                  <div className="grid grid-cols-2 gap-2 text-xs">
                    <input
                      type="text"
                      value={vcName}
                      onChange={(e) => setVcName(e.target.value)}
                      placeholder="Full Name"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="text"
                      value={vcOrg}
                      onChange={(e) => setVcOrg(e.target.value)}
                      placeholder="Company / Organization"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="text"
                      value={vcPhone}
                      onChange={(e) => setVcPhone(e.target.value)}
                      placeholder="Phone (+1 ...)"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="email"
                      value={vcEmail}
                      onChange={(e) => setVcEmail(e.target.value)}
                      placeholder="Email"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="url"
                      value={vcUrl}
                      onChange={(e) => setVcUrl(e.target.value)}
                      placeholder="Website URL"
                      className="col-span-2 rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                  </div>
                )}

                {payloadMode === "email" && (
                  <div className="space-y-2 text-xs">
                    <div className="grid grid-cols-2 gap-2">
                      <input
                        type="email"
                        value={emailTo}
                        onChange={(e) => setEmailTo(e.target.value)}
                        placeholder="Recipient Email"
                        className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                      />
                      <input
                        type="text"
                        value={emailSubj}
                        onChange={(e) => setEmailSubj(e.target.value)}
                        placeholder="Subject"
                        className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                      />
                    </div>
                    <input
                      type="text"
                      value={emailBody}
                      onChange={(e) => setEmailBody(e.target.value)}
                      placeholder="Optional message body..."
                      className="w-full rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                  </div>
                )}

                {payloadMode === "phone" && (
                  <div className="grid grid-cols-2 gap-2 text-xs">
                    <input
                      type="tel"
                      value={phoneNum}
                      onChange={(e) => setPhoneNum(e.target.value)}
                      placeholder="Phone Number (+1...)"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="text"
                      value={smsMsg}
                      onChange={(e) => setSmsMsg(e.target.value)}
                      placeholder="Optional SMS text (leave blank for Call)"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                  </div>
                )}

                {payloadMode === "calendar" && (
                  <div className="grid grid-cols-2 gap-2 text-xs">
                    <input
                      type="text"
                      value={calTitle}
                      onChange={(e) => setCalTitle(e.target.value)}
                      placeholder="Event Title"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="text"
                      value={calLoc}
                      onChange={(e) => setCalLoc(e.target.value)}
                      placeholder="Location (optional)"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="text"
                      value={calStart}
                      onChange={(e) => setCalStart(e.target.value)}
                      placeholder="Start (YYYYMMDDTHHMMSSZ)"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                    <input
                      type="text"
                      value={calEnd}
                      onChange={(e) => setCalEnd(e.target.value)}
                      placeholder="End (YYYYMMDDTHHMMSSZ)"
                      className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 dark:border-zinc-800 dark:bg-zinc-900"
                    />
                  </div>
                )}
              </div>

              {/* Quick Style Presets */}
              <div className="space-y-1.5">
                <span className="text-[11px] font-medium text-zinc-500">Quick Style Presets</span>
                <div className="flex flex-wrap gap-1.5">
                  {(
                    [
                      ["classic", "Classic"],
                      ["dots", "Modern Dots"],
                      ["indigo", "Indigo Gradient"],
                      ["dark", "Dark Mode"],
                      ["minimal", "Transparent Diamond"],
                    ] as const
                  ).map(([id, label]) => (
                    <button
                      key={id}
                      type="button"
                      onClick={() => applyPreset(id)}
                      className="rounded-lg border border-zinc-200 bg-zinc-50 px-2.5 py-1 text-[11px] font-medium text-zinc-700 hover:border-indigo-400 hover:text-indigo-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300 cursor-pointer"
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              {/* Shapes */}
              <div className="grid grid-cols-2 gap-3 text-[11px]">
                <div className="space-y-1">
                  <span className="text-zinc-500">Module Dots</span>
                  <div className="grid grid-cols-4 gap-1">
                    {(["square", "rounded", "dots", "diamond"] as const).map((st) => (
                      <button
                        key={st}
                        type="button"
                        onClick={() => setModuleStyle(st)}
                        className={`rounded-md border py-1 capitalize transition cursor-pointer ${
                          moduleStyle === st
                            ? "border-indigo-500 bg-indigo-600 text-white"
                            : "border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                        }`}
                      >
                        {st}
                      </button>
                    ))}
                  </div>
                </div>
                <div className="space-y-1">
                  <span className="text-zinc-500">Corner Eyes</span>
                  <div className="grid grid-cols-3 gap-1">
                    {(["square", "rounded", "circle"] as const).map((ey) => (
                      <button
                        key={ey}
                        type="button"
                        onClick={() => setEyeStyle(ey)}
                        className={`rounded-md border py-1 capitalize transition cursor-pointer ${
                          eyeStyle === ey
                            ? "border-indigo-500 bg-indigo-600 text-white"
                            : "border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                        }`}
                      >
                        {ey}
                      </button>
                    ))}
                  </div>
                </div>
              </div>

              {/* Colors & Gradient */}
              <div className="grid grid-cols-2 gap-2 text-[11px]">
                <label className="flex items-center justify-between rounded-lg border border-zinc-200 px-2.5 py-1.5 dark:border-zinc-800">
                  <span className="text-zinc-500">Foreground</span>
                  <input
                    type="color"
                    value={darkHex}
                    onChange={(e) => setDarkHex(e.target.value)}
                    className="h-5 w-7 cursor-pointer border-0 bg-transparent"
                  />
                </label>
                <label className="flex items-center justify-between rounded-lg border border-zinc-200 px-2.5 py-1.5 dark:border-zinc-800">
                  <span className="flex items-center gap-1.5 text-zinc-500">
                    <input
                      type="checkbox"
                      checked={transparentBg}
                      onChange={(e) => setTransparentBg(e.target.checked)}
                      className="accent-indigo-600"
                    />
                    {transparentBg ? "Transparent BG" : "Background"}
                  </span>
                  {!transparentBg && (
                    <input
                      type="color"
                      value={lightHex}
                      onChange={(e) => setLightHex(e.target.value)}
                      className="h-5 w-7 cursor-pointer border-0 bg-transparent"
                    />
                  )}
                </label>
                <label className="flex items-center justify-between rounded-lg border border-zinc-200 px-2.5 py-1.5 dark:border-zinc-800">
                  <span className="flex items-center gap-1.5 text-zinc-500">
                    <input
                      type="checkbox"
                      checked={useGradient}
                      onChange={(e) => setUseGradient(e.target.checked)}
                      className="accent-indigo-600"
                    />
                    Gradient End
                  </span>
                  {useGradient && (
                    <input
                      type="color"
                      value={gradientHex}
                      onChange={(e) => setGradientHex(e.target.value)}
                      className="h-5 w-7 cursor-pointer border-0 bg-transparent"
                    />
                  )}
                </label>
                <label className="flex items-center justify-between rounded-lg border border-zinc-200 px-2.5 py-1.5 dark:border-zinc-800">
                  <span className="flex items-center gap-1.5 text-zinc-500">
                    <input
                      type="checkbox"
                      checked={useEyeColor}
                      onChange={(e) => setUseEyeColor(e.target.checked)}
                      className="accent-indigo-600"
                    />
                    Eye Accent
                  </span>
                  {useEyeColor && (
                    <input
                      type="color"
                      value={eyeHex}
                      onChange={(e) => setEyeHex(e.target.value)}
                      className="h-5 w-7 cursor-pointer border-0 bg-transparent"
                    />
                  )}
                </label>
              </div>

              {/* Center Logo & CTA Frame */}
              <div className="grid grid-cols-2 gap-2 text-[11px]">
                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => void handlePickLogo()}
                    className="flex min-w-0 flex-1 items-center gap-1.5 rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-left text-zinc-700 hover:bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-200 cursor-pointer"
                  >
                    <ImagePlus className="h-3.5 w-3.5 text-indigo-500 shrink-0" />
                    <span className="truncate">
                      {logoPath ? logoPath.split(/[\\/]/).pop() : "Embed Center Logo..."}
                    </span>
                  </button>
                  {logoPath && (
                    <button
                      type="button"
                      onClick={() => setLogoPath(null)}
                      className="p-1 text-zinc-400 hover:text-red-500 cursor-pointer"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  )}
                </div>
                <input
                  type="text"
                  value={frameLabel}
                  onChange={(e) => setFrameLabel(e.target.value)}
                  placeholder="CTA Frame Label (e.g. SCAN ME)"
                  className="rounded-lg border border-zinc-200 bg-white px-2.5 py-1.5 text-zinc-800 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-100"
                />
              </div>

              {/* Fine Controls: EC, Margin, Size, Logo Scale */}
              <div className="grid grid-cols-3 gap-2 text-[11px]">
                <label className="space-y-0.5">
                  <span className="text-zinc-500">Error Correction</span>
                  <select
                    value={logoPath ? "high" : ecLevel}
                    disabled={Boolean(logoPath)}
                    onChange={(e) => setEcLevel(e.target.value as QrErrorCorrection)}
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900"
                  >
                    <option value="low">Low (7%)</option>
                    <option value="medium">Medium (15%)</option>
                    <option value="quartile">Quartile (25%)</option>
                    <option value="high">High (30%)</option>
                  </select>
                </label>
                <label className="space-y-0.5">
                  <span className="text-zinc-500">Margin ({marginModules} mod)</span>
                  <input
                    type="range"
                    min={1}
                    max={8}
                    value={marginModules}
                    onChange={(e) => setMarginModules(Number(e.target.value))}
                    className="w-full accent-indigo-600"
                  />
                </label>
                <label className="space-y-0.5">
                  <span className="text-zinc-500">Export Size</span>
                  <select
                    value={exportSize}
                    onChange={(e) => setExportSize(Number(e.target.value))}
                    className="w-full rounded-lg border border-zinc-200 bg-white px-2 py-1 dark:border-zinc-800 dark:bg-zinc-900"
                  >
                    <option value={512}>512 px</option>
                    <option value={1024}>1024 px</option>
                    <option value={2048}>2048 px</option>
                    <option value={4096}>4096 px</option>
                  </select>
                </label>
              </div>
              {logoPath && (
                <label className="block space-y-0.5 text-[11px]">
                  <span className="flex justify-between text-zinc-500">
                    <span>Logo Size (Auto High EC 30%)</span>
                    <span>{logoScalePercent}%</span>
                  </span>
                  <input
                    type="range"
                    min={12}
                    max={26}
                    step={1}
                    value={logoScalePercent}
                    onChange={(e) => setLogoScalePercent(Number(e.target.value))}
                    className="w-full accent-indigo-600"
                  />
                </label>
              )}
            </div>

            {/* Right Column: Live Preview + Export Actions */}
            <div className="flex flex-col items-center justify-between gap-4 rounded-2xl border border-zinc-200 bg-zinc-50/70 p-4 dark:border-zinc-800 dark:bg-zinc-900/60 md:col-span-5">
              <div className="flex flex-1 items-center justify-center w-full">
                {svg ? (
                  <div
                    className="w-60 max-w-full overflow-hidden rounded-xl shadow-md [&>svg]:h-auto [&>svg]:w-full"
                    dangerouslySetInnerHTML={{ __html: svg }}
                  />
                ) : (
                  <div className="flex h-56 w-56 items-center justify-center rounded-xl border border-dashed border-zinc-300 text-xs text-zinc-400 dark:border-zinc-700">
                    Fill payload fields to preview QR
                  </div>
                )}
              </div>

              {status && (
                <p className="text-center text-[11px] font-medium text-emerald-500">
                  {status}
                </p>
              )}

              <div className="w-full space-y-2">
                <div className="grid grid-cols-2 gap-1.5">
                  <button
                    type="button"
                    disabled={!effectiveContent}
                    onClick={() => void handleExport("png")}
                    className="inline-flex items-center justify-center gap-1.5 rounded-xl bg-indigo-600 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40 cursor-pointer"
                  >
                    <Download className="h-3.5 w-3.5" />
                    PNG ({exportSize}px)
                  </button>
                  <button
                    type="button"
                    disabled={!effectiveContent}
                    onClick={() => void handleExport("svg")}
                    className="inline-flex items-center justify-center gap-1.5 rounded-xl border border-zinc-200 bg-white py-2 text-xs font-semibold text-zinc-800 hover:bg-zinc-100 disabled:opacity-40 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-200 cursor-pointer"
                  >
                    <Download className="h-3.5 w-3.5" />
                    Vector SVG
                  </button>
                </div>
                <div className="grid grid-cols-3 gap-1.5">
                  <button
                    type="button"
                    disabled={!effectiveContent}
                    onClick={() => void handleExport("webp")}
                    className="rounded-lg border border-zinc-200 bg-white py-1.5 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 disabled:opacity-40 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-300 cursor-pointer"
                  >
                    WebP
                  </button>
                  <button
                    type="button"
                    disabled={!effectiveContent}
                    onClick={() => void handleExport("pdf")}
                    className="rounded-lg border border-zinc-200 bg-white py-1.5 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 disabled:opacity-40 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-300 cursor-pointer"
                  >
                    PDF
                  </button>
                  <button
                    type="button"
                    disabled={!svg}
                    onClick={() => void handleCopySvg()}
                    className="inline-flex items-center justify-center gap-1 rounded-lg border border-zinc-200 bg-white py-1.5 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 disabled:opacity-40 dark:border-zinc-700 dark:bg-zinc-950 dark:text-zinc-300 cursor-pointer"
                  >
                    {copied ? <Check className="h-3 w-3 text-emerald-500" /> : <Copy className="h-3 w-3" />}
                    {copied ? "Copied" : "Copy SVG"}
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}

        {tab === "scan" && (
          <div className="flex-1 space-y-4 overflow-y-auto p-6">
            <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed border-zinc-300 bg-zinc-50/70 p-8 text-center dark:border-zinc-700 dark:bg-zinc-900/50">
              <ScanLine className="h-8 w-8 text-indigo-500" />
              <div>
                <p className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                  Offline QR Code Scanner & Decoder
                </p>
                <p className="text-xs text-zinc-500">
                  Pick any screenshot, photo, or artwork (PNG, JPG, WebP) to decode all embedded QR codes locally.
                </p>
              </div>
              <button
                type="button"
                onClick={() => void handlePickScanImage()}
                className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 cursor-pointer"
              >
                {scanning ? "Scanning..." : "Choose Image to Scan"}
              </button>
              {scanPath && (
                <p className="text-[11px] text-zinc-400">
                  File: {scanPath.split(/[\\/]/).pop()}
                </p>
              )}
            </div>

            {status && (
              <p className="text-center text-xs font-medium text-amber-500">{status}</p>
            )}

            {decodedList.length > 0 && (
              <div className="space-y-2">
                {decodedList.map((qr, i) => (
                  <div
                    key={i}
                    className="flex items-start justify-between gap-3 rounded-xl border border-zinc-200 bg-white p-3.5 dark:border-zinc-800 dark:bg-zinc-900"
                  >
                    <div className="min-w-0 flex-1 space-y-1">
                      <span className="inline-block rounded-full bg-indigo-500/15 px-2 py-0.5 text-[10px] font-semibold uppercase text-indigo-600 dark:text-indigo-300">
                        {qr.kind}
                      </span>
                      <p className="break-all font-mono text-xs text-zinc-900 dark:text-zinc-100">
                        {qr.content}
                      </p>
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => void navigator.clipboard.writeText(qr.content)}
                        className="rounded-lg border border-zinc-200 px-2.5 py-1 text-[11px] font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:text-zinc-200 cursor-pointer"
                      >
                        Copy
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setPayloadMode("url");
                          setRawContent(qr.content);
                          setTab("generate");
                        }}
                        className="rounded-lg bg-indigo-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-indigo-500 cursor-pointer"
                      >
                        Restyle
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {tab === "batch" && (
          <div className="flex-1 space-y-4 overflow-y-auto p-6">
            <div className="space-y-1">
              <p className="text-xs font-semibold text-zinc-900 dark:text-zinc-100">
                Parallel Batch CSV / Text → Branded QR Pack
              </p>
              <p className="text-[11px] text-zinc-500">
                Enter one entry per line as <code>filename,content</code> (or just <code>content</code>). All QR codes inherit your current Designer colors, dot shape, logo, and CTA frame.
              </p>
            </div>
            <textarea
              rows={8}
              value={batchText}
              onChange={(e) => setBatchText(e.target.value)}
              className="w-full rounded-xl border border-zinc-200 bg-white p-3 font-mono text-xs text-zinc-900 outline-none focus:border-indigo-500 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-100"
            />
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2 text-xs">
                <span className="text-zinc-500">Format:</span>
                {(["png", "svg", "webp", "pdf"] as const).map((fmt) => (
                  <button
                    key={fmt}
                    type="button"
                    onClick={() => setBatchFormat(fmt)}
                    className={`rounded-lg border px-2.5 py-1 uppercase font-medium cursor-pointer ${
                      batchFormat === fmt
                        ? "border-indigo-500 bg-indigo-600 text-white"
                        : "border-zinc-200 bg-white text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-300"
                    }`}
                  >
                    {fmt}
                  </button>
                ))}
              </div>
              <div className="flex items-center gap-2">
                <select
                  value={sheetGrid}
                  onChange={(e) => setSheetGrid(e.target.value as "2x3" | "3x4" | "4x5")}
                  title="A4 sticker grid layout"
                  className="rounded-lg border border-zinc-200 bg-white px-2 py-1.5 text-xs dark:border-zinc-800 dark:bg-zinc-900"
                >
                  <option value="2x3">2x3 (6/page)</option>
                  <option value="3x4">3x4 (12/page)</option>
                  <option value="4x5">4x5 (20/page)</option>
                </select>
                <button
                  type="button"
                  onClick={() => void handleRunSheetPdf()}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-indigo-500/40 bg-indigo-500/10 px-3 py-2 text-xs font-semibold text-indigo-600 hover:bg-indigo-500/20 dark:text-indigo-300 cursor-pointer"
                >
                  <Download className="h-3.5 w-3.5" />
                  Printable A4 Sheet (PDF)
                </button>
                <button
                  type="button"
                  onClick={() => void handleRunBatch()}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 cursor-pointer"
                >
                  <Download className="h-3.5 w-3.5" />
                  Export Batch Folder
                </button>
              </div>
            </div>
            {status && (
              <p className="text-center text-xs font-medium text-emerald-500">{status}</p>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
