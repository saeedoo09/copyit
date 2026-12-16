// Every string the pages show, in Arabic (فصحى) and English.
// Numbers are always written with Latin digits, in both languages.

const nf = new Intl.NumberFormat("en");
export const num = (n) => nf.format(n);

// Arabic plural forms: one, two, few (3–10), many (11–99), other (100, 0…).
const arRules = new Intl.PluralRules("ar");
function arCount(n, [one, two, few, many, other]) {
  switch (arRules.select(n)) {
    case "one": return one;
    case "two": return two;
    case "few": return `${num(n)} ${few}`;
    case "many": return `${num(n)} ${many}`;
    default: return `${num(n)} ${other}`;
  }
}
const enCount = (n, one, many) => (n === 1 ? `1 ${one}` : `${num(n)} ${many}`);

const ar = {
  items: (n) => arCount(n, ["عنصر واحد", "عنصران", "عناصر", "عنصرًا", "عنصر"]),
  files: (n) => arCount(n, ["ملف واحد", "ملفان", "ملفات", "ملفًا", "ملف"]),
  secs: (n) => arCount(n, ["ثانية واحدة", "ثانيتان", "ثوانٍ", "ثانية", "ثانية"]),

  minimize: "تصغير", maximize: "تكبير", close_win: "إغلاق",
  cancel: "إلغاء", close: "إغلاق", cont: "متابعة", start: "ابدأ", copy: "نسخ", move: "نقل", back: "رجوع",
  settings: "الإعدادات",

  // Home
  drop: "اسحب الملفات والمجلدات إلى هنا", drop_here: "أفلت لإضافتها", or: "أو",
  pick_files: "اختر ملفات", pick_folder: "اختر مجلدًا",
  recent: "آخر العمليات", view_all: "عرض الكل", nothing_yet: "لم تنسخ أي شيء بعد.",
  sel: (items, size) => `${items} · ${size}`, counting: "جارٍ العد…",
  to: "إلى", choose_dest: "اختر الوجهة", recent_places: "الأماكن الأخيرة",
  update_ready: (v) => `يتوفر الإصدار ${v}`, install_update: "تثبيت التحديث",
  download_new: "تنزيل النسخة الجديدة", installing: "جارٍ تثبيت التحديث…",
  update_busy: "يمكنك تثبيته بعد انتهاء النسخ",
  resume_t: "لم تكتمل عملية نسخ سابقة",
  resume_p: (n, dest, pct) => `توقف نسخ ${ar.items(n)} إلى ${dest} عند ${pct}%.`,
  resume_p_move: (n, dest, pct) => `توقف نقل ${ar.items(n)} إلى ${dest} عند ${pct}%.`,
  resume: "متابعة", discard: "تجاهل",

  // Copy window
  copying: (n) => `جارٍ نسخ ${ar.items(n)}`, moving: (n) => `جارٍ نقل ${ar.items(n)}`,
  copy_t: "نسخ", move_t: "نقل",
  from: "من", preparing: (n) => `جارٍ تجهيز الملفات… عُثر على ${ar.items(n)}`,
  of: (a, b) => `<b class="n">${a}</b> من ${b}`,
  stage_copy: "جارٍ النسخ", stage_verify: "جارٍ التحقق", finishing: "جارٍ الإنهاء…",
  paused: "متوقف مؤقتًا", waiting: "في الانتظار: عملية أخرى تستخدم القرص نفسه",
  speed: "السرعة", left: "الوقت المتبقي", items_l: "العناصر",
  verify: "التحقق من الملفات بعد النسخ", verify_move: "التحقق مفعّل دائمًا عند النقل",
  w_nothing: "عند الانتهاء: لا تفعل شيئًا", w_close: "عند الانتهاء: أغلق النافذة", w_off: "عند الانتهاء: أوقف تشغيل الجهاز",
  files_l: "الملفات", all: "الكل", errs: "الأخطاء",
  st_done: "تم", st_wait: "في الانتظار", st_skip: "تم التخطي", st_fail: "فشل",
  skip: "تخطي", pause: "إيقاف مؤقت", resume_btn: "استئناف",

  // Cut prompt
  cut_t: "هل تريد نقل هذه الملفات أم نسخها؟", cut_p: "لقد قصصت هذه الملفات (Ctrl+X).",
  cut_move_s: "تُحذف الملفات الأصلية بعد التحقق منها", cut_copy_s: "تبقى الملفات الأصلية في مكانها",
  dont_ask: "لا تسألني مرة أخرى",

  // File exists
  c_t: "هذا الملف موجود بالفعل",
  c_p: (n) => (n === 1 ? "يوجد ملف بالاسم نفسه في الوجهة." : `يوجد ${ar.files(n)} بالاسم نفسه في الوجهة.`),
  c_src: "الملف الجديد", c_dst: (dir) => `الموجود في ${dir}`, newer: "أحدث",
  o_newer: "استبدال إذا كان الجديد أحدث", o_newer_s: "مقترح: يحتفظ بأحدث نسخة من كل ملف",
  o_replace: "استبدال", o_replace_s: "الكتابة فوق الملف الموجود",
  o_skip: "تخطي", o_skip_s: "إبقاء الملف الموجود كما هو",
  o_both: "الاحتفاظ بالاثنين",
  c_all: (n) => `تطبيق على كل الملفات (${num(n)})`,

  // A file failed (when set to ask)
  e_t: "تعذّر نسخ ملف", retry: "حاول مجددًا", stop_copy: "إيقاف النسخ",

  // Low space
  s_t: "لا توجد مساحة كافية",
  s_p: (need, drive, free) => `يحتاج النسخ إلى ${need}، والمتاح في ${drive} ${free} فقط.`,
  start_anyway: "ابدأ على أي حال",

  // Stop?
  stop_t: "إيقاف النسخ؟", stop_p: "ستبقى الملفات التي نُسخت بالفعل في الوجهة.",
  stop: "إيقاف", keep_copying: "متابعة النسخ",

  // Finished
  d_copy: "اكتمل النسخ", d_move: "اكتمل النقل", d_err: "اكتمل النسخ مع أخطاء", d_err_move: "اكتمل النقل مع أخطاء",
  d_stop: "تم إيقاف النسخ", d_stop_move: "تم إيقاف النقل",
  d_p: (a, b, size, dest) => `نُسخ ${num(a)} من ${ar.items(b)} (${size}) إلى ${dest}`,
  d_p_move: (a, b, size, dest) => `نُقل ${num(a)} من ${ar.items(b)} (${size}) إلى ${dest}`,
  avg: "متوسط السرعة", verified: "تم التحقق", took: "المدة",
  failed_t: (n) => `لم يُنسخ ${ar.files(n)}`, retry_all: "حاول الكل",
  report: "نسخ التقرير إلى الحافظة", report_done: "تم نسخ التقرير",
  open_dest: "فتح الوجهة",
  shutdown_in: (s) => `سيتم إيقاف تشغيل الجهاز خلال ${ar.secs(s)}`, cancel_shutdown: "إلغاء الإيقاف",

  // Reasons
  r_in_use: "الملف مفتوح في برنامج آخر", r_access_denied: "لا توجد صلاحية للوصول", r_disk_full: "القرص ممتلئ",
  r_not_found: "لم يعد الملف موجودًا", r_disconnected: "تم فصل القرص", r_verify_mismatch: "النسخة لا تطابق الأصل",
  r_linked_folder: "مجلد مرتبط (تم تخطيه)", r_other: (c) => `خطأ غير معروف (${c})`,

  // Could not start
  se_t: "تعذّر بدء النسخ", se_inside: "لا يمكن نسخ مجلد إلى داخل نفسه.", se_empty: "لا يوجد شيء لنسخه.",
  se_dest: "تعذّر إنشاء مجلد الوجهة.",

  // History
  history: "السجل", clear_history: "مسح السجل", h_empty: "السجل فارغ.",
  h_finished: "اكتمل", h_errors: "مع أخطاء", h_cancelled: "أُلغي", run_again: "تكرار النسخ",

  // Settings
  set_t: "إعدادات copyIT",
  p_look: "المظهر", p_gen: "عام", p_cpy: "النسخ", p_win: "Windows", p_abt: "حول البرنامج",
  lang: "اللغة", lang_s: "«مثل Windows» يتبع لغة النظام", like_windows: "مثل Windows",
  theme: "السمة", accent: "اللون الأساسي", light: "فاتح", dark: "داكن",
  acc_w: "استخدام لون Windows", acc_ws: "يأخذ اللون من إعدادات التخصيص",
  transparent: "نوافذ شفافة", transparent_s: "Mica في Windows 11 وAcrylic في Windows 10",
  g_when: "عند انتهاء النسخ", g_whens: "ينطبق على كل عملية جديدة",
  wd_nothing: "لا تفعل شيئًا", wd_close: "أغلق النافذة", wd_off: "أوقف تشغيل الجهاز",
  g_snd: "صوت عند الانتهاء", g_snds: "صوت قصير عند انتهاء العملية أو توقفها",
  g_ntf: "الإشعارات", g_ntfs: "عند الانتهاء أو عند الحاجة إلى قرارك",
  g_q: "طابور لكل قرص", g_qs: "تنتظر العملية الجديدة دورها إذا كانت تستخدم القرص نفسه",
  g_h: "السجل", g_hs: "يحتفظ copyIT بآخر 100 عملية",
  k_conf: "إذا كان الملف موجودًا", k_confs: "ما يحدث دون أن يسألك", ask: "اسألني",
  k_vs: "يقارن بصمة BLAKE3 لكل ملف بعد نسخه، ويستغرق ذلك ضعف الوقت تقريبًا. مفعّل دائمًا عند النقل",
  k_keep: "الاحتفاظ بالتواريخ والخصائص", k_keeps: "تاريخ التعديل والإنشاء، ومخفي، وللقراءة فقط",
  k_err: "إذا فشل نسخ ملف", k_errs: "الملفات المفتوحة أو التي لا يمكن قراءتها",
  k_err_retry: "المحاولة 3 مرات ثم التخطي", k_err_skip: "التخطي فورًا",
  k_cut: "بعد القص (Ctrl+X)", k_cuts: "ما يحدث عند اللصق باستخدام copyIT",
  k_cut_move: "نقل دائمًا", k_cut_copy: "نسخ دائمًا",
  i_menu: "قائمة النقر بزر الماوس الأيمن",
  i_menus: "تضيف «لصق باستخدام copyIT» و«نقل إلى هنا باستخدام copyIT»",
  i_portable: "غير متاحة في النسخة المحمولة",
  i_ctrl: "استبدال النسخ في Windows", i_ctrls: "عند الضغط على Ctrl+V يُفتح copyIT بدلًا من شريط Windows",
  soon: "قريبًا",
  a_upd: "التحقق من التحديثات تلقائيًا", a_upds: "مرة كل يوم", check_now: "التحقق الآن",
  checking: "جارٍ التحقق…", up_to_date: "لديك أحدث إصدار", update_err: "تعذّر التحقق من التحديثات",
  a_src: "الكود المصدري", a_srcs: "مفتوح المصدر على GitHub", open: "فتح",
  a_lic: "الرخصة", a_lics: "MIT: استخدمه وعدّله بحرية", portable_ed: "النسخة المحمولة",
};

const en = {
  items: (n) => enCount(n, "item", "items"),
  files: (n) => enCount(n, "file", "files"),
  secs: (n) => enCount(n, "second", "seconds"),

  minimize: "Minimize", maximize: "Maximize", close_win: "Close",
  cancel: "Cancel", close: "Close", cont: "Continue", start: "Start", copy: "Copy", move: "Move", back: "Back",
  settings: "Settings",

  drop: "Drag files and folders here", drop_here: "Drop to add them", or: "or",
  pick_files: "Choose files", pick_folder: "Choose a folder",
  recent: "Recent jobs", view_all: "View all", nothing_yet: "Nothing copied yet.",
  sel: (items, size) => `${items} · ${size}`, counting: "Counting…",
  to: "To", choose_dest: "Choose destination", recent_places: "Recent places",
  update_ready: (v) => `Version ${v} is available`, install_update: "Install update",
  download_new: "Download the new version", installing: "Installing the update…",
  update_busy: "You can install it when copying finishes",
  resume_t: "A previous copy didn't finish",
  resume_p: (n, dest, pct) => `Copying ${en.items(n)} to ${dest} stopped at ${pct}%.`,
  resume_p_move: (n, dest, pct) => `Moving ${en.items(n)} to ${dest} stopped at ${pct}%.`,
  resume: "Resume", discard: "Discard",

  copying: (n) => `Copying ${en.items(n)}`, moving: (n) => `Moving ${en.items(n)}`,
  copy_t: "Copy", move_t: "Move",
  from: "From", preparing: (n) => `Preparing… found ${en.items(n)}`,
  of: (a, b) => `<b class="n">${a}</b> of ${b}`,
  stage_copy: "Copying", stage_verify: "Verifying", finishing: "Finishing…",
  paused: "Paused", waiting: "Waiting: another job is using the same drive",
  speed: "Speed", left: "Time left", items_l: "Items",
  verify: "Verify files after copying", verify_move: "Moving always verifies",
  w_nothing: "When done: Do nothing", w_close: "When done: Close window", w_off: "When done: Shut down",
  files_l: "Files", all: "All", errs: "Errors",
  st_done: "Done", st_wait: "Waiting", st_skip: "Skipped", st_fail: "Failed",
  skip: "Skip", pause: "Pause", resume_btn: "Resume",

  cut_t: "Move or copy these files?", cut_p: "You cut these files (Ctrl+X).",
  cut_move_s: "Originals are deleted after they're verified", cut_copy_s: "Originals stay where they are",
  dont_ask: "Don't ask me again",

  c_t: "This file already exists",
  c_p: (n) => (n === 1 ? "A file with the same name is already in the destination." : `${num(n)} files with the same name are already in the destination.`),
  c_src: "New file", c_dst: (dir) => `In ${dir}`, newer: "Newer",
  o_newer: "Replace if newer", o_newer_s: "Recommended: keeps the latest version of each file",
  o_replace: "Replace", o_replace_s: "Overwrite the existing file",
  o_skip: "Skip", o_skip_s: "Leave the existing file as it is",
  o_both: "Keep both",
  c_all: (n) => `Do this for all ${num(n)} files`,

  e_t: "A file couldn't be copied", retry: "Retry", stop_copy: "Stop copying",

  s_t: "Not enough space",
  s_p: (need, drive, free) => `This copy needs ${need}, but ${drive} has only ${free} free.`,
  start_anyway: "Start anyway",

  stop_t: "Stop copying?", stop_p: "Files already copied will stay in the destination.",
  stop: "Stop", keep_copying: "Keep copying",

  d_copy: "Copy finished", d_move: "Move finished", d_err: "Copy finished with errors", d_err_move: "Move finished with errors",
  d_stop: "Copy stopped", d_stop_move: "Move stopped",
  d_p: (a, b, size, dest) => `Copied ${num(a)} of ${en.items(b)} (${size}) to ${dest}`,
  d_p_move: (a, b, size, dest) => `Moved ${num(a)} of ${en.items(b)} (${size}) to ${dest}`,
  avg: "Average speed", verified: "Verified", took: "Took",
  failed_t: (n) => (n === 1 ? "1 file wasn't copied" : `${num(n)} files weren't copied`), retry_all: "Retry all",
  report: "Copy report to clipboard", report_done: "Report copied",
  open_dest: "Open destination",
  shutdown_in: (s) => `Shutting down in ${en.secs(s)}`, cancel_shutdown: "Cancel shutdown",

  r_in_use: "The file is open in another program", r_access_denied: "Access denied", r_disk_full: "The disk is full",
  r_not_found: "The file no longer exists", r_disconnected: "The drive was disconnected",
  r_verify_mismatch: "The copy doesn't match the original", r_linked_folder: "Linked folder (skipped)",
  r_other: (c) => `Unknown error (${c})`,

  se_t: "Couldn't start copying", se_inside: "A folder can't be copied into itself.", se_empty: "There's nothing to copy.",
  se_dest: "The destination folder couldn't be created.",

  history: "History", clear_history: "Clear history", h_empty: "History is empty.",
  h_finished: "Finished", h_errors: "With errors", h_cancelled: "Cancelled", run_again: "Run again",

  set_t: "copyIT Settings",
  p_look: "Appearance", p_gen: "General", p_cpy: "Copying", p_win: "Windows", p_abt: "About",
  lang: "Language", lang_s: "“Use Windows” follows the system language", like_windows: "Use Windows",
  theme: "Theme", accent: "Accent color", light: "Light", dark: "Dark",
  acc_w: "Use Windows accent color", acc_ws: "Takes the color from Personalization settings",
  transparent: "Transparent windows", transparent_s: "Mica on Windows 11, Acrylic on Windows 10",
  g_when: "When copying finishes", g_whens: "Applies to every new job",
  wd_nothing: "Do nothing", wd_close: "Close window", wd_off: "Shut down",
  g_snd: "Sound when done", g_snds: "A short sound when a job finishes or stops",
  g_ntf: "Notifications", g_ntfs: "When a job finishes or needs your decision",
  g_q: "One queue per drive", g_qs: "A new job waits its turn if it uses the same drive",
  g_h: "History", g_hs: "copyIT keeps the last 100 jobs",
  k_conf: "If a file exists", k_confs: "What happens without asking", ask: "Ask me",
  k_vs: "Compares each file's BLAKE3 hash after it's copied; this takes about twice as long. Always on when moving",
  k_keep: "Keep dates and attributes", k_keeps: "Modified and created dates, hidden, read-only",
  k_err: "If a file fails", k_errs: "Files that are open or can't be read",
  k_err_retry: "Try 3 times, then skip", k_err_skip: "Skip right away",
  k_cut: "After cutting (Ctrl+X)", k_cuts: "What pasting with copyIT does",
  k_cut_move: "Always move", k_cut_copy: "Always copy",
  i_menu: "Right-click menu", i_menus: "Adds “Paste with copyIT” and “Move here with copyIT”",
  i_portable: "Not available in the portable version",
  i_ctrl: "Replace Windows copy", i_ctrls: "Ctrl+V opens copyIT instead of the Windows bar",
  soon: "Coming soon",
  a_upd: "Check for updates automatically", a_upds: "Once a day", check_now: "Check now",
  checking: "Checking…", up_to_date: "You have the latest version", update_err: "Couldn't check for updates",
  a_src: "Source code", a_srcs: "Open source on GitHub", open: "Open",
  a_lic: "License", a_lics: "MIT: use and change it freely", portable_ed: "Portable version",
};

const TABLES = { ar, en };
let current = "en";

export function setLang(setting) {
  current = setting === "ar" || setting === "en"
    ? setting
    : (navigator.language || "en").toLowerCase().startsWith("ar") ? "ar" : "en";
  document.documentElement.lang = current;
  document.documentElement.dir = current === "ar" ? "rtl" : "ltr";
  return current;
}

export const lang = () => current;

/** A string, or a function for strings with numbers in them. */
export function t(key, ...args) {
  const v = TABLES[current][key] ?? TABLES.en[key] ?? key;
  return typeof v === "function" ? v(...args) : v;
}

/** Sizes the way Windows shows them (1 KB = 1024 bytes). */
export function size(bytes) {
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0, v = bytes;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  if (i === 0) return `${num(v)} B`;
  return `${v >= 100 ? Math.round(v) : v.toFixed(1).replace(/\.0$/, "")} ${u[i]}`;
}

export const speed = (bps) => `${size(bps)}/s`;

export function duration(secs) {
  secs = Math.max(0, Math.round(secs));
  const h = Math.floor(secs / 3600), m = Math.floor((secs % 3600) / 60), s = secs % 60;
  const pad = (x) => String(x).padStart(2, "0");
  return h ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

export function date(unixSecs) {
  const loc = current === "ar" ? "ar-EG-u-nu-latn" : "en-GB";
  return new Intl.DateTimeFormat(loc, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })
    .format(new Date(unixSecs * 1000));
}

export function reason(r) {
  if (!r) return "";
  return r.kind === "other" ? t("r_other", r.code ?? 0) : t(`r_${r.kind}`);
}
