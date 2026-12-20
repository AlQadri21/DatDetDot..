"use strict";
var $ = function(id){ return document.getElementById(id); };
var PAGE_SIZE = 50, PICKER_MAX = 80, EXTRA_MAX = 60, ALLDATA_PAGE = 60;
var BUILTIN_PH_THUMB = "assets/foto-kosong-thumb.jpg";
var IMG_BASE = "http://datdetdot.localhost";
var SETTINGS_KEY = "datdetdot-v2-settings";

var invoke = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core.invoke : null;
var tauriEvent = window.__TAURI__ && window.__TAURI__.event ? window.__TAURI__.event : null;
var tauriWebview = window.__TAURI__ && window.__TAURI__.webview ? window.__TAURI__.webview : null;

var state = {
  appVersion: "",
  excelFileName: "",
  excelFilePath: "",
  excelBase: "",
  sheets: [],
  activeSheet: "",
  headers: [],
  nameCol: 0,
  dateCol: null,
  dateTemplate: "",
  swapDayMonth: false,
  totalRows: 0,
  photoCount: 0,
  photoRootName: "",
  photoRootPath: "",
  webpCount: 0,
  thumbGen: 1,
  counts: { total: 0, photos: 0, matched: 0, exact: 0, similar: 0, manual: 0, miss: 0, ignored: 0, extra: 0 },
  todoRows: 0,
  dateCounts: { ok: 0, ragu: 0, gagal: 0, curiga: 0, ditukar: 0, manual: 0, needsCheck: 0 },
  dateSuspectSwap: false,
  imgCol: "@Foto",
  mergePath: "",
  mergeDir: "",
  autoSaveWarning: null,
  autoSaveNotes: [],
  ph: { enabled: false, source: "builtin", upload: null },
  phThumbSeq: 0,
  busyZip: false
};

var view = { page: 1, mode: "all", q: "" };
var allDataView = { page: 1, q: "" };
var pickerRow = -1, pickerRowName = "";
var dateEditRow = -1;
var renderSeq = 0;
var pickerSeq = 0;
var allDataSeq = 0;
var lastSnapRev = 0;
var procBarHideTimer = null;

/* ---------- Utilities ---------- */
function esc(s){
  return String(s == null ? "" : s).replace(/[&<>"']/g, function(c){
    return {"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c];
  });
}
function toast(msg){
  var t = $("toast"); t.textContent = msg; t.classList.add("show");
  clearTimeout(t._h); t._h = setTimeout(function(){ t.classList.remove("show"); }, 3400);
}
function pulseSaveStrip(){
  var strip = $("saveStrip");
  if (!strip || strip.classList.contains("hidden") || strip.classList.contains("warn")) return;
  strip.classList.remove("pulse");
  void strip.offsetWidth;
  strip.classList.add("pulse");
}
function debounce(fn, ms){
  var h; return function(){ var a = arguments, s = this; clearTimeout(h); h = setTimeout(function(){ fn.apply(s, a); }, ms); };
}
function photoInitialSvg(label){
  var init = (label || "?").split(/\s+/).map(function(w){ return w.charAt(0); }).join("").slice(0, 2).toUpperCase() || "?";
  var svg = '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><rect width="80" height="80" fill="#262626"/><text x="40" y="50" font-family="sans-serif" font-size="26" font-weight="bold" fill="#ffffff" text-anchor="middle">' + esc(init) + "</text></svg>";
  return "data:image/svg+xml;utf8," + encodeURIComponent(svg);
}
function thumbSrc(id){ return IMG_BASE + "/thumb/" + id + "?g=" + state.thumbGen; }
function previewSrc(id){ return IMG_BASE + "/preview/" + id + "?g=" + state.thumbGen; }
function customPhThumbSrc(){ return IMG_BASE + "/custom-ph?t=" + state.phThumbSeq; }
function phThumbSrc(){
  if (state.ph.source === "upload" && state.ph.upload){
    return state.ph.upload.hasThumb ? customPhThumbSrc() : photoInitialSvg(state.ph.upload.name);
  }
  return BUILTIN_PH_THUMB;
}
function hasActivePlaceholder(){
  if (!state.ph.enabled) return false;
  if (state.ph.source === "upload") return !!state.ph.upload;
  return true;
}
function subfolderLabel(p){
  if (!p || !p.rel) return "";
  var parts = p.rel.split("/");
  // rel is "<root>/<sub1>/<file>" when inside subfolder; hide root & file when flat
  if (parts.length <= 2) return "";
  return parts.slice(1, -1).join("/");
}
function isCompactBarActive(){
  return !!state.excelFileName && state.photoCount > 0;
}

/* ---------- Pixel-grid loader ---------- */
function pixelLoader(label, opts){
  opts = opts || {};
  var el = document.createElement("div");
  el.className = "px-loader"; el.setAttribute("role", "status");
  var grid = document.createElement("span");
  grid.className = "px-grid"; grid.setAttribute("aria-hidden", "true");
  for (var i = 0; i < 9; i++){
    var cell = document.createElement("i");
    var r = Math.floor(i / 3), c = i % 3;
    cell.style.animationDelay = ((c + Math.abs(r - 1)) * 90) + "ms";
    grid.appendChild(cell);
  }
  var lab = document.createElement("span");
  lab.className = "px-label"; lab.textContent = label;
  el.appendChild(grid); el.appendChild(lab);
  var timer = null;
  if (opts.elapsed !== false){
    var time = document.createElement("span");
    time.className = "px-time"; time.textContent = "0.0s";
    el.appendChild(time);
    var ds = 0;
    timer = setInterval(function(){
      ds++;
      var total = ds / 10;
      time.textContent = total < 60 ? total.toFixed(1) + "s"
        : Math.floor(total / 60) + "m " + (total % 60).toFixed(1) + "s";
    }, 100);
  }
  el.setLabel = function(t){ lab.textContent = t; };
  el.stop = function(){ if (timer) clearInterval(timer); };
  return el;
}
function showLoader(slotId, label, opts){
  clearLoader(slotId);
  var slot = $(slotId); if (!slot) return null;
  var loader = pixelLoader(label, opts);
  slot.appendChild(loader);
  slot.classList.remove("hidden");
  return loader;
}
function clearLoader(slotId){
  var slot = $(slotId); if (!slot) return;
  var old = slot.querySelector(".px-loader");
  if (old && old.stop) old.stop();
  slot.innerHTML = "";
  if (slotId === "compactLoading") slot.classList.add("hidden");
}
function excelLoaderSlot(){ return isCompactBarActive() ? "compactLoading" : "excelLoading"; }
function fotoLoaderSlot(){ return isCompactBarActive() ? "compactLoading" : "fotoLoading"; }

/* ---------- Wait bar & Load errors ---------- */
var loadErrorTimer = null;
function clearLoadError(){
  clearTimeout(loadErrorTimer); loadErrorTimer = null;
  var bar = $("waitBar"); if (!bar) return;
  bar.dataset.error = "";
  bar.classList.remove("error");
}
function showLoadError(msg){
  var bar = $("waitBar"); if (!bar){ toast(msg); return; }
  clearLoadError();
  clearLoader("waitBar");
  bar.dataset.error = "1";
  bar.dataset.label = "";
  bar.classList.add("error");
  bar.innerHTML = '<span class="match-label">' + esc(msg) + '</span><span class="match-track">Gagal</span>';
  bar.classList.remove("hidden");
  loadErrorTimer = setTimeout(function(){
    if (bar.dataset.error === "1"){
      bar.classList.add("hidden"); bar.classList.remove("error");
      bar.dataset.error = ""; bar.innerHTML = "";
    }
  }, 8000);
}
function updateWaitBar(){
  var bar = $("waitBar"); if (!bar) return;
  if (bar.dataset.error === "1") return;
  var hasExcelFile = !!state.excelFileName;
  var label = "";
  if (hasExcelFile && state.totalRows === 0){
    label = "Sheet \u201c" + (state.activeSheet || "aktif") + "\u201d kosong — tidak ada baris data. Pilih sheet lain di atas.";
  } else if (state.totalRows > 0 && state.photoCount === 0){
    label = "Langkah terakhir: pilih folder foto agar file _merge.txt langsung jadi otomatis";
  } else if (!hasExcelFile && state.photoCount > 0){
    label = "Langkah terakhir: pilih file Excel/CSV/TXT agar file _merge.txt langsung jadi otomatis";
  }
  if (!label){ bar.classList.add("hidden"); bar.dataset.label = ""; clearLoader("waitBar"); return; }
  if (bar.dataset.label !== label){
    bar.dataset.label = label;
    showLoader("waitBar", label, { elapsed: false });
  }
  bar.classList.remove("hidden");
}

/* ---------- Persistensi preferensi ringan ---------- */
function savePrefs(){
  var phSrc = document.querySelector('input[name="phsrc"]:checked');
  var srcVal = phSrc ? phSrc.value : "builtin";
  // Only persist phEnable when builtin is active (upload path isn't stored across sessions)
  var phEnabledToSave = (srcVal === "builtin") ? $("phEnable").checked : false;
  var prefs = {
    dateTemplate: $("dateTplSel").value,
    imgCol: $("imgColInput").value,
    customFmt: $("customFmtSel").value,
    phEnable: phEnabledToSave,
    phSource: srcVal
  };
  try { localStorage.setItem(SETTINGS_KEY, JSON.stringify(prefs)); } catch (e) {}
}
function loadPrefs(){
  try {
    return JSON.parse(localStorage.getItem(SETTINGS_KEY) || "null") || {};
  } catch (e) {
    return {};
  }
}

/* ---------- Placeholder UI ---------- */
function updatePhUI(){
  $("phBody").classList.toggle("hidden", !state.ph.enabled);
  $("phBuiltin").classList.toggle("hidden", state.ph.source !== "builtin");
  $("phUpload").classList.toggle("hidden", state.ph.source !== "upload");
  var up = state.ph.upload;
  var showPrev = !!(up && up.hasThumb);
  $("phUploadPrev").classList.toggle("hidden", !showPrev);
  $("phUploadEmpty").classList.toggle("hidden", showPrev);
  if (up){
    if (showPrev){
      $("phUploadPrev").src = customPhThumbSrc();
    } else {
      $("phUploadPrev").removeAttribute("src");
      $("phUploadEmpty").textContent = (up.name.split(".").pop() || "IMG").toUpperCase();
    }
    $("phUploadName").textContent = up.name;
    $("phUploadDims").textContent = up.width
      ? (up.width + " × " + up.height + " px · " + Math.max(1, Math.round(up.sizeBytes / 1024)) + " KB")
      : "File siap digunakan sebagai foto pengganti.";
  } else {
    $("phUploadPrev").removeAttribute("src");
    $("phUploadEmpty").textContent = "belum ada";
    $("phUploadName").textContent = "Belum ada gambar dipilih";
    $("phUploadDims").textContent = "Format JPG, PNG, TIF, PSD, WEBP, atau JFIF.";
  }
  $("phRemoveBtn").disabled = !up;
  $("phCopyBtn").disabled = !up;
  $("phPickBtn").textContent = up ? "Ganti gambar" : "Pilih gambar";
}

function collectExportOptions(){
  var stem = state.excelBase || "data-merge-indesign";
  if (state.sheets.length > 1 && state.activeSheet) stem = state.excelBase + " - " + state.activeSheet;
  return {
    mode: "abs",
    sep: "\\",
    fmt: $("customFmtSel").value || "txt",
    prefix: "",
    imgCol: ($("imgColInput").value || "").trim() || "@Foto",
    outName: stem
  };
}

function syncSheetSelect(selEl){
  selEl.innerHTML = state.sheets.map(function(n, i){
    return '<option value="' + i + '"' + (n === state.activeSheet ? " selected" : "") + ">" + esc(n) + "</option>";
  }).join("");
  var activeIdx = state.sheets.indexOf(state.activeSheet);
  if (activeIdx >= 0) selEl.value = String(activeIdx);
}

/* ---------- Apply unified backend snapshot ---------- */
function applySnapshot(snap, opts){
  opts = opts || {};
  if (snap && typeof snap.rev === "number" && snap.rev > 0){
    if (snap.rev < lastSnapRev) return Promise.resolve();
    lastSnapRev = snap.rev;
  }
  clearLoadError();
  if (snap.appVersion){
    state.appVersion = snap.appVersion;
    $("footerVer").textContent = "© DuxyDux 2026 · DatDetDot Desktop v" + snap.appVersion + " · Rust Native · 100% Offline";
  }
  state.excelFileName = snap.excelFileName || "";
  state.excelFilePath = snap.excelFilePath || "";
  state.excelBase = snap.excelBase || "";
  state.sheets = snap.sheets || [];
  state.activeSheet = snap.activeSheet || "";
  state.headers = snap.headers || [];
  state.nameCol = snap.nameCol || 0;
  state.dateCol = snap.dateCol != null ? snap.dateCol : null;
  state.dateTemplate = snap.dateTemplate || "";
  state.swapDayMonth = !!snap.swapDayMonth;
  state.totalRows = snap.totalRows || 0;
  state.photoCount = snap.photoCount || 0;
  state.photoRootName = snap.photoRootName || "";
  state.photoRootPath = snap.photoRootPath || "";
  state.webpCount = snap.webpCount || 0;
  state.thumbGen = snap.thumbGen || 1;
  state.counts = snap.counts || state.counts;
  state.todoRows = snap.todoRows != null ? snap.todoRows : 0;
  state.dateCounts = snap.dateCounts || state.dateCounts;
  state.dateSuspectSwap = !!snap.dateSuspectSwap;
  state.imgCol = snap.imgCol || "@Foto";
  state.mergePath = snap.mergePath || "";
  state.mergeDir = snap.mergeDir || "";
  state.autoSaveWarning = snap.autoSaveWarning || null;
  state.autoSaveNotes = snap.autoSaveNotes || [];
  if (snap.ph) state.ph = snap.ph;

  var hasExcel = !!state.excelFileName;
  var hasPhotos = state.photoCount > 0;
  var complete = state.totalRows > 0 && hasPhotos;
  var compact = hasExcel && hasPhotos;

  // Toggle full dropzones vs 1-row compact bar
  $("fullDropGrid").classList.toggle("hidden", compact);
  $("compactFileBar").classList.toggle("hidden", !compact);

  // Sync full dropzones
  $("stExcel").textContent = hasExcel ? (state.totalRows + " baris") : "belum dipilih";
  $("dropExcel").classList.toggle("has", hasExcel);
  if (hasExcel){
    $("excelName").textContent = state.excelFileName + (state.sheets.length > 1 ? (" · " + state.sheets.length + " sheet") : "");
    $("excelName").classList.remove("hidden");
  } else {
    $("excelName").textContent = "";
    $("excelName").classList.add("hidden");
  }
  $("excelMetaBar").classList.toggle("hidden", !hasExcel);
  if (hasExcel){
    syncSheetSelect($("sheetSel"));
    $("sheetField").classList.toggle("hidden", state.sheets.length <= 1);
    var nameHdr = state.headers[state.nameCol] || "-";
    var dateHdr = state.dateCol != null ? (state.headers[state.dateCol] || "-") : "tidak ada";
    $("colSummary").textContent = "Nama: " + nameHdr + " · Tgl: " + dateHdr;
  }

  $("stFoto").textContent = hasPhotos ? (state.photoCount + " foto") : "belum dipilih";
  $("dropFoto").classList.toggle("has", hasPhotos);
  if (hasPhotos){
    $("fotoName").textContent = state.photoCount + " foto · " + (state.photoRootPath || state.photoRootName);
    $("fotoName").classList.remove("hidden");
  } else {
    $("fotoName").textContent = "";
    $("fotoName").classList.add("hidden");
  }

  // Sync compact 1-row file bar
  if (compact){
    $("cbExcelName").textContent = state.excelFileName + " (" + state.totalRows + ")";
    $("cbExcelName").title = state.excelFilePath || state.excelFileName;
    syncSheetSelect($("cbSheetSel"));
    $("cbSheetField").classList.toggle("hidden", state.sheets.length <= 1);
    $("cbFotoName").textContent = state.photoCount + " foto · " + (state.photoRootName || "folder");
    $("cbFotoName").title = state.photoRootPath || state.photoRootName;
  }

  // Action bar buttons
  $("dateTplSel").value = state.dateTemplate;
  $("chkSwapDate").checked = state.swapDayMonth;
  $("btnOpenResult").disabled = !state.mergePath && !state.mergeDir;
  $("btnRerun").disabled = !hasExcel && !hasPhotos;
  $("btnAllData").disabled = !complete;
  $("btnZip").disabled = !complete || state.busyZip;
  $("btnQuickZip").disabled = !complete || state.busyZip;
  $("btnSaveAs").disabled = !complete;
  $("btnCopyMiss").disabled = !complete;
  $("btnReset").classList.toggle("hidden", !hasExcel && !hasPhotos);

  // Sync placeholder UI
  $("phEnable").checked = !!state.ph.enabled;
  document.querySelectorAll('input[name="phsrc"]').forEach(function(r){
    r.checked = (r.value === (state.ph.source || "builtin"));
  });
  updatePhUI();

  // Auto-save strip
  var strip = $("saveStrip");
  if (state.autoSaveWarning){
    strip.classList.remove("hidden");
    strip.classList.add("warn");
    $("saveStripMsg").textContent = state.autoSaveWarning;
    $("saveStripMsg").title = state.autoSaveWarning;
    $("btnRetrySave").classList.remove("hidden");
  } else if (state.mergePath){
    strip.classList.remove("hidden", "warn");
    var extraNote = state.autoSaveNotes.length ? (" · " + state.autoSaveNotes[0]) : "";
    var txt = "Tersimpan otomatis: " + state.mergePath + extraNote;
    $("saveStripMsg").textContent = txt;
    $("saveStripMsg").title = txt;
    $("btnRetrySave").classList.add("hidden");
    if (opts.pulseSave) pulseSaveStrip();
  } else {
    strip.classList.add("hidden");
    $("btnRetrySave").classList.add("hidden");
  }

  // Visible WEBP / JFIF / BMP warning banner (no longer hidden inside drawer!)
  var showFmt = complete && state.webpCount > 0;
  $("fmtBanner").classList.toggle("hidden", !showFmt);
  if (showFmt){
    $("fmtBannerMsg").textContent = "Ada " + state.webpCount + " foto WEBP / JFIF / BMP — InDesign lama bisa menolaknya. Klik Buat paket ZIP agar otomatis dikonversi ke JPG.";
  }

  // Swapped date warning banner
  var showSwap = complete && state.dateCol != null && state.dateSuspectSwap;
  $("swapBanner").classList.toggle("hidden", !showSwap);
  if (showSwap){
    var nSus = state.swapDayMonth ? state.dateCounts.ditukar : state.dateCounts.curiga;
    $("swapBannerMsg").textContent = state.swapDayMonth
      ? (nSus + " tanggal sudah ditukar hari↔bulan (status DITUKAR). Periksa kembali sebelum cetak.")
      : (nSus + " tanggal KEMUNGKINAN TERTUKAR hari↔bulan (efek format Excel US). Cek ke data asli dulu.");
  }

  updateWaitBar();
  return render(opts);
}

/* ---------- Filter & Chip Tabs UI ---------- */
function syncFilterUI(){
  $("chkTodoOnly").checked = (view.mode === "todo");
  $("btnClearFilter").classList.toggle("hidden", view.mode === "all" && !view.q.trim());
  document.querySelectorAll("#statChips .chip-tab").forEach(function(btn){
    var chip = btn.getAttribute("data-chip");
    btn.classList.toggle("active", view.mode === chip);
  });
}

function setMode(m){
  view.mode = m;
  view.page = 1;
  syncFilterUI();
  render();
}

function formatDateBadge(status){
  switch (status){
    case "OK": return '<span class="badge ok">OK</span>';
    case "DITUKAR": return '<span class="badge man">Ditukar</span>';
    case "MANUAL": return '<span class="badge man">Manual</span>';
    case "CURIGA": return '<span class="badge warn">Curiga tertukar</span>';
    case "RAGU": return '<span class="badge warn">Ragu · cek</span>';
    case "GAGAL": return '<span class="badge none">Gagal baca</span>';
    default: return "";
  }
}

/* ---------- Main Table Render ---------- */
function render(opts){
  opts = opts || {};
  var mySeq = ++renderSeq;
  var complete = state.totalRows > 0 && state.photoCount > 0;
  $("hasilSection").classList.toggle("hidden", !complete);
  if (!complete) return Promise.resolve();

  var c = state.counts;
  var dc = state.dateCounts;
  var okTotal = (c.exact || 0) + (c.manual || 0);

  $("cntOk").textContent = okTotal;
  $("cntSim").textContent = c.similar || 0;
  $("cntMiss").textContent = c.miss || 0;
  $("cntDate").textContent = dc.needsCheck || 0;
  $("cntTotal").textContent = c.total || 0;
  $("chipDate").classList.toggle("hidden", state.dateCol == null);

  var sumParts = [];
  if (state.todoRows > 0) sumParts.push(state.todoRows + " perlu dicek");
  else sumParts.push("Semua siap");
  if (c.ignored > 0) sumParts.push(c.ignored + " diabaikan");
  $("matchSummary").textContent = sumParts.join(" · ");

  syncFilterUI();

  var pRows = invoke("query_rows", {
    page: view.page,
    pageSize: PAGE_SIZE,
    mode: view.mode,
    query: view.q
  });
  var pExtra = invoke("get_extra_photos", { limit: EXTRA_MAX });

  return Promise.all([pRows, pExtra]).then(function(res){
    if (mySeq !== renderSeq) return;
    var pageData = res[0], extras = res[1];
    view.page = pageData.page;
    state.thumbGen = pageData.thumbGen;
    var hasDate = !!pageData.hasDateCol;
    $("thDate").classList.toggle("hidden", !hasDate);

    var usePh = hasActivePlaceholder();
    var phName = state.ph.source === "upload" && state.ph.upload ? state.ph.upload.name : "foto-kosong.jpg";
    var phImg = phThumbSrc();
    var missIndices = [];
    var html = "";

    pageData.rows.forEach(function(item){
      var ri = item.rowIndex;
      var p = item.photo;
      var isIgnored = item.matchKind === "ignored";
      var badge, photoCell;

      if (isIgnored){
        badge = '<span class="badge muted">Diabaikan</span>';
      } else if (p && item.matchKind === "exact"){
        badge = '<span class="badge ok">Cocok</span>';
      } else if (p && item.matchKind === "similar"){
        badge = '<span class="badge sim">Cek · ' + Math.round(item.score * 100) + '%</span>';
      } else if (p){
        badge = '<span class="badge man">Manual</span>';
      } else if (usePh){
        badge = '<span class="badge ph">Pengganti</span>';
      } else {
        badge = '<span class="badge none">Tanpa foto</span>';
      }

      if (p){
        var subDir = subfolderLabel(p);
        photoCell = '<div class="photocell"><img class="thumb" data-label="' + esc(p.base) + '" data-view="' + ri + '" loading="lazy" decoding="async" title="Klik untuk perbesar" src="' + thumbSrc(p.id) + '" alt="Foto ' + esc(item.name) + '" /><div><div class="pf" title="' + esc(p.fullPath) + '">' + esc(p.fileName) + "</div>" + (subDir ? '<div class="pp" title="' + esc(p.fullPath) + '">' + esc(subDir) + "</div>" : "") + "</div></div>";
      } else if (isIgnored){
        photoCell = '<div class="photocell"><div class="thumb-ph">—</div><div class="pp">catatan (tidak masuk _merge.txt)</div></div>';
      } else if (usePh){
        photoCell = '<div class="photocell"><img class="thumb" loading="lazy" decoding="async" src="' + phImg + '" alt="Foto pengganti" /><div><div class="pf">' + esc(phName) + '</div><div class="pp">pengganti otomatis</div></div></div>';
      } else {
        photoCell = '<div class="photocell"><div class="thumb-ph">—</div><div class="pp">belum ada foto</div></div>';
      }

      var sug = (!p && !isIgnored) ? '<div class="suggest" data-sug-slot="' + ri + '"></div>' : "";
      if (!p && !isIgnored) missIndices.push(ri);

      var dateTd = "";
      if (hasDate){
        var df = item.dateFormatted || item.dateOriginal || "";
        var origDiff = (item.dateOriginal && item.dateFormatted && item.dateOriginal !== item.dateFormatted)
          ? '<div class="do">asli: ' + esc(item.dateOriginal) + "</div>" : "";
        var db = formatDateBadge(item.dateStatus);
        dateTd = '<td class="datecell"><div class="df">' + esc(df || "—") + "</div>" + origDiff + (db ? '<div class="db">' + db + "</div>" : "") + "</td>";
      }

      var confirmBtn = (p && item.matchKind === "similar")
        ? '<button class="btn xs confirm" type="button" data-confirm="' + ri + ':' + p.id + '" title="Setujui foto ini">✓ Benar</button>'
        : "";
      var actHtml = '<div class="act-btns">' +
        confirmBtn +
        '<button class="btn xs" type="button" data-pick="' + ri + '" data-rname="' + esc(item.name) + '">' + (p ? "Ganti" : "Pilih foto") + "</button>" +
        (hasDate ? '<button class="btn xs" type="button" data-edit-date="' + ri + '" data-rname="' + esc(item.name) + '" data-dorig="' + esc(item.dateOriginal) + '" data-dfmt="' + esc(item.dateFormatted) + '">Tgl</button>' : "") +
        (item.hasManualFix ? '<button class="btn xs ghost" type="button" data-reset-row="' + ri + '" title="Kembalikan hasil otomatis baris ini">Reset</button>' : "") +
        "</div>";

      html += '<tr data-row="' + ri + '"' + (isIgnored ? ' class="row-ignored"' : "") + ">" +
        '<td class="num">' + (ri + 1) + "</td>" +
        "<td><strong>" + esc(item.name || "(kosong)") + "</strong>" + sug + "</td>" +
        "<td>" + photoCell + "</td>" +
        "<td>" + badge + "</td>" +
        dateTd +
        '<td class="col-act">' + actHtml + "</td></tr>";
    });

    $("tbody").innerHTML = html;
    $("emptyState").classList.toggle("hidden", pageData.rows.length > 0);
    var start = (pageData.page - 1) * PAGE_SIZE;
    $("pageInfo").textContent = pageData.totalFiltered
      ? ((start + 1) + "–" + (start + pageData.rows.length) + " dari " + pageData.totalFiltered + " · Hal " + pageData.page + "/" + pageData.pages)
      : "";
    $("pagePrev").disabled = pageData.page <= 1;
    $("pageNext").disabled = pageData.page >= pageData.pages;

    $("extraSection").classList.toggle("hidden", extras.total === 0);
    $("extraCount").textContent = extras.total ? ("(" + extras.total + ")") : "";
    $("extraChips").innerHTML = extras.items.map(function(rel){
      return '<span class="chip">' + esc(rel) + "</span>";
    }).join("") + (extras.total > extras.items.length ? '<span class="chip">+ ' + (extras.total - extras.items.length) + " lainnya</span>" : "");

    if (opts.onRendered) opts.onRendered();

    if (missIndices.length){
      invoke("get_suggestions", { rowIndices: missIndices }).then(function(map){
        if (mySeq !== renderSeq || !map) return;
        Object.keys(map).forEach(function(k){
          var sugs = map[k];
          var slot = document.querySelector('[data-sug-slot="' + k + '"]');
          if (!slot || !sugs || !sugs.length) return;
          slot.innerHTML = "Saran: " + sugs.map(function(x){
            return '<button type="button" data-sug="' + k + ":" + x.photoId + '">' + esc(x.fileName) + " (" + Math.round(x.score * 100) + "%)</button>";
          }).join(" · ");
        });
      }).catch(function(){});
    }
  }).catch(function(err){
    toast("Gagal menampilkan tabel: " + String(err));
  });
}

/* ---------- Scroll Anchoring ---------- */
function captureRowView(ri){
  var cap = { y: window.pageYOffset || 0, top: null };
  var rowEl = document.querySelector('tr[data-row="' + ri + '"]');
  if (rowEl) cap.top = rowEl.getBoundingClientRect().top;
  return cap;
}
function restoreRowView(cap, ri){
  if (!cap) return;
  function apply(){
    var rowEl = document.querySelector('tr[data-row="' + ri + '"]');
    if (rowEl && cap.top != null){
      var d = rowEl.getBoundingClientRect().top - cap.top;
      if (d) window.scrollTo(0, (window.pageYOffset || 0) + d);
    } else {
      var maxY = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
      var y = Math.min(cap.y, maxY);
      if (Math.abs((window.pageYOffset || 0) - y) > 1) window.scrollTo(0, y);
    }
  }
  apply();
  if (window.requestAnimationFrame) requestAnimationFrame(apply);
}

/* ---------- Row Actions (auto-save _merge.txt in Rust) ---------- */
function assignPhoto(ri, pid){
  var view0 = captureRowView(ri);
  return invoke("assign_photo", { rowIndex: ri, photoId: pid }).then(function(snap){
    return applySnapshot(snap, { pulseSave: true, onRendered: function(){ restoreRowView(view0, ri); } });
  }).catch(function(err){ toast("Gagal mengganti foto: " + String(err)); });
}

function resetRowEdits(ri){
  var view0 = captureRowView(ri);
  return invoke("reset_row_edits", { rowIndex: ri }).then(function(snap){
    return applySnapshot(snap, { pulseSave: true, onRendered: function(){ restoreRowView(view0, ri); } });
  }).catch(function(err){ toast("Gagal mereset baris: " + String(err)); });
}

/* ---------- File & Folder Pickers ---------- */
function handleLoadToast(snap, kind){
  if (snap.autoSaveWarning){
    toast(snap.autoSaveWarning);
    return;
  }
  if (kind === "excel"){
    var msg = "Data terbaca: " + snap.totalRows + " baris.";
    if (snap.mergePath) msg += " _merge.txt otomatis tersimpan.";
    toast(msg);
  } else if (kind === "photos"){
    var pmsg = snap.photoCount + " foto terbaca.";
    if (snap.scanDupCount) pmsg += " " + snap.scanDupCount + " nama ganda di subfolder.";
    if (snap.mergePath) pmsg += " _merge.txt otomatis tersimpan.";
    toast(pmsg);
  } else if (kind === "rerun"){
    var extra = snap.autoSaveNotes && snap.autoSaveNotes.length ? (" " + snap.autoSaveNotes[snap.autoSaveNotes.length - 1]) : "";
    toast((snap.mergePath ? "Proses ulang selesai — _merge.txt diperbarui." : "Proses ulang selesai.") + extra);
  }
}

function doPickExcel(){
  var slot = excelLoaderSlot();
  showLoader(slot, "Membaca file data");
  invoke("pick_excel_dialog").then(function(snap){
    clearLoader(slot);
    if (!snap) return;
    view.page = 1;
    applySnapshot(snap, { pulseSave: true });
    handleLoadToast(snap, "excel");
  }).catch(function(err){
    clearLoader(slot);
    showLoadError(String(err));
  });
}
function doLoadExcelPath(path){
  var slot = excelLoaderSlot();
  showLoader(slot, "Membaca file data");
  return invoke("load_excel_path", { path: path }).then(function(snap){
    clearLoader(slot);
    view.page = 1;
    applySnapshot(snap, { pulseSave: true });
    handleLoadToast(snap, "excel");
  }).catch(function(err){
    clearLoader(slot);
    showLoadError(String(err));
  });
}
function doPickPhotoFolder(){
  var slot = fotoLoaderSlot();
  showLoader(slot, "Memindai folder foto");
  invoke("pick_photo_folder_dialog").then(function(snap){
    clearLoader(slot);
    if (!snap) return;
    view.page = 1;
    applySnapshot(snap, { pulseSave: true });
    handleLoadToast(snap, "photos");
  }).catch(function(err){
    clearLoader(slot);
    showLoadError(String(err));
  });
}
function doPickPhotoFiles(){
  var slot = fotoLoaderSlot();
  showLoader(slot, "Memindai file foto");
  invoke("pick_photo_files_dialog").then(function(snap){
    clearLoader(slot);
    if (!snap) return;
    view.page = 1;
    applySnapshot(snap, { pulseSave: true });
    handleLoadToast(snap, "photos");
  }).catch(function(err){
    clearLoader(slot);
    showLoadError(String(err));
  });
}
function doLoadPhotoPaths(paths){
  var slot = fotoLoaderSlot();
  showLoader(slot, "Memindai folder foto");
  invoke("load_photos_from_paths", { paths: paths }).then(function(snap){
    clearLoader(slot);
    view.page = 1;
    applySnapshot(snap, { pulseSave: true });
    handleLoadToast(snap, "photos");
  }).catch(function(err){
    clearLoader(slot);
    showLoadError(String(err));
  });
}
function doRerun(){
  $("btnRerun").disabled = true;
  invoke("rerun_auto_merge").then(function(snap){
    applySnapshot(snap, { pulseSave: true });
    handleLoadToast(snap, "rerun");
  }).catch(function(err){
    $("btnRerun").disabled = false;
    toast("Gagal memproses ulang: " + String(err));
  });
}

function handleSheetSwitch(selEl){
  var idx = parseInt(selEl.value, 10);
  var name = state.sheets[idx];
  if (name == null) return;
  invoke("select_sheet", { sheetName: name }).then(function(snap){
    view.page = 1;
    applySnapshot(snap, { pulseSave: true });
    if (snap.totalRows > 0){
      toast("Sheet: " + snap.activeSheet + (snap.mergePath ? " · _merge.txt diperbarui." : "."));
    }
  }).catch(function(err){ showLoadError(String(err)); });
}

/* ---------- Modal: Kolom ---------- */
function openColModal(){
  if (!state.headers.length) return;
  $("modalNameCol").innerHTML = state.headers.map(function(h, i){
    return '<option value="' + i + '"' + (i === state.nameCol ? " selected" : "") + ">" + esc(h) + "</option>";
  }).join("");
  $("modalDateCol").innerHTML = '<option value="">(Tidak ada kolom tanggal)</option>' +
    state.headers.map(function(h, i){
      return '<option value="' + i + '"' + (state.dateCol === i ? " selected" : "") + ">" + esc(h) + "</option>";
    }).join("");
  $("colModalBk").classList.remove("hidden");
}
function closeColModal(){ $("colModalBk").classList.add("hidden"); }

/* ---------- Modal: Edit Tanggal ---------- */
function openDateModal(ri, rname, orig, fmt){
  dateEditRow = ri;
  $("dateModalWho").textContent = "Baris " + (ri + 1) + " · " + (rname || "(tanpa nama)");
  $("dateModalInput").value = fmt || orig || "";
  $("dateModalOrig").textContent = orig ? ("Nilai asli di Excel: " + orig) : "Nilai asli di Excel kosong.";
  $("dateModalErr").classList.add("hidden");
  $("dateModalErr").textContent = "";
  $("dateModalBk").classList.remove("hidden");
  setTimeout(function(){ $("dateModalInput").focus(); $("dateModalInput").select(); }, 30);
}
function closeDateModal(){ $("dateModalBk").classList.add("hidden"); dateEditRow = -1; }
function saveDateModal(clearToOriginal){
  if (dateEditRow < 0) return;
  var ri = dateEditRow;
  var val = clearToOriginal ? null : $("dateModalInput").value;
  var view0 = captureRowView(ri);
  invoke("edit_row_date", { rowIndex: ri, text: val }).then(function(snap){
    closeDateModal();
    applySnapshot(snap, { pulseSave: true, onRendered: function(){ restoreRowView(view0, ri); } });
  }).catch(function(err){
    $("dateModalErr").textContent = String(err);
    $("dateModalErr").classList.remove("hidden");
  });
}

/* ---------- Modal: Semua Data ---------- */
function openAllDataModal(){
  allDataView.page = 1;
  allDataView.q = "";
  $("allDataSearch").value = "";
  $("allDataSub").textContent = state.mergePath
    ? ("Isi persis file: " + state.mergePath)
    : "Isi persis yang akan ditulis ke _merge.txt (baris diabaikan tidak disertakan).";
  $("allDataBk").classList.remove("hidden");
  renderAllDataModal();
}
function closeAllDataModal(){ $("allDataBk").classList.add("hidden"); }
function renderAllDataModal(){
  var mySeq = ++allDataSeq;
  invoke("get_all_data_table", {
    page: allDataView.page,
    pageSize: ALLDATA_PAGE,
    query: allDataView.q
  }).then(function(res){
    if (mySeq !== allDataSeq || !res) return;
    allDataView.page = res.page;
    $("allDataHead").innerHTML = "<tr><th>#</th>" + res.headers.map(function(h){
      return "<th>" + esc(h) + "</th>";
    }).join("") + "</tr>";
    var start = (res.page - 1) * ALLDATA_PAGE;
    $("allDataBody").innerHTML = res.rows.length
      ? res.rows.map(function(r, idx){
          return '<tr><td class="num">' + (start + idx + 1) + "</td>" + r.map(function(cell){
            return '<td title="' + esc(cell) + '">' + esc(cell) + "</td>";
          }).join("") + "</tr>";
        }).join("")
      : '<tr><td colspan="' + (res.headers.length + 1) + '" class="empty">Tidak ada data yang cocok.</td></tr>';
    $("allDataInfo").textContent = res.totalFiltered + " baris aktif";
    $("allDataPageInfo").textContent = "Halaman " + res.page + "/" + res.pages;
    $("allDataPrev").disabled = res.page <= 1;
    $("allDataNext").disabled = res.page >= res.pages;
  }).catch(function(err){
    toast("Gagal memuat tabel lengkap: " + String(err));
  });
}

/* ---------- Modal: Picker Foto ---------- */
function openPicker(ri, rname){
  pickerRow = ri;
  pickerRowName = rname || "(nama kosong)";
  $("pickerWho").textContent = "Memilih foto untuk " + pickerRowName + " · " + state.photoCount + " foto tersedia";
  $("pickerSearch").value = "";
  $("pickerBk").classList.remove("hidden");
  renderPicker("");
  setTimeout(function(){ $("pickerSearch").focus(); }, 30);
}
function closePicker(){ $("pickerBk").classList.add("hidden"); pickerRow = -1; }
function renderPicker(q){
  if (pickerRow < 0) return;
  var mySeq = ++pickerSeq;
  invoke("query_picker_photos", { rowIndex: pickerRow, query: q || "", limit: PICKER_MAX }).then(function(res){
    if (mySeq !== pickerSeq || !res || pickerRow < 0) return;
    state.thumbGen = res.thumbGen;
    var hasCurrent = res.items.some(function(it){ return it.isCurrent; });
    $("pickerUnassign").classList.toggle("hidden", !hasCurrent);
    var html = res.items.map(function(it){
      var usedOther = it.usedByRow != null;
      return '<button type="button" data-pick-id="' + it.id + '"' + (usedOther ? " disabled" : "") + ">" +
        '<img class="thumb sm-thumb" data-label="' + esc(it.fileName) + '" loading="lazy" decoding="async" src="' + thumbSrc(it.id) + '" alt="" />' +
        '<span><span class="pf">' + esc(it.fileName) + '</span><br/><span class="pp">' + esc(it.rel) + "</span></span>" +
        (usedOther ? '<span class="used">dipakai baris ' + (it.usedByRow + 1) + "</span>" : "") +
        (it.isCurrent ? '<span class="used" style="color:var(--accent)">sedang dipakai</span>' : "") +
        "</button>";
    }).join("");
    $("pickerList").innerHTML = html || '<div class="empty">Tidak ada foto yang cocok.</div>';
    $("pickerNote").textContent = res.total > PICKER_MAX
      ? "Menampilkan " + PICKER_MAX + " dari " + res.total + " foto. Ketik nama untuk mempersempit."
      : (res.total + " foto ditampilkan.");
  }).catch(function(err){
    toast("Gagal memuat daftar foto: " + String(err));
  });
}

/* ---------- Modal: Lightbox Zoom & Pan (mengikuti filter aktif!) ---------- */
var lbList = [], lbPos = -1;
var lbScale = 1, lbTx = 0, lbTy = 0;
function clampLbPan(){
  var st = $("lbStage"); if (!st) return;
  var mx = st.clientWidth * (lbScale - 1) / 2, my = st.clientHeight * (lbScale - 1) / 2;
  if (lbTx > mx) lbTx = mx; if (lbTx < -mx) lbTx = -mx;
  if (lbTy > my) lbTy = my; if (lbTy < -my) lbTy = -my;
}
function applyLbZoom(){
  clampLbPan();
  var img = $("lbImg");
  img.style.transform = "translate(" + lbTx + "px, " + lbTy + "px) scale(" + lbScale + ")";
  img.classList.toggle("zoomed", lbScale > 1);
  $("lbZoomPct").textContent = Math.round(lbScale * 100) + "%";
  $("lbZoomOut").disabled = lbScale <= 1.001;
  $("lbZoomFit").disabled = lbScale <= 1.001;
}
function setLbZoom(ns, fx, fy){
  ns = Math.min(5, Math.max(1, ns));
  var r = ns / lbScale;
  lbTx = fx - (fx - lbTx) * r;
  lbTy = fy - (fy - lbTy) * r;
  lbScale = ns;
  if (lbScale === 1){ lbTx = 0; lbTy = 0; }
  applyLbZoom();
}
function resetLbZoom(){ lbScale = 1; lbTx = 0; lbTy = 0; applyLbZoom(); }
function lbFocal(cx, cy){
  var r = $("lbStage").getBoundingClientRect();
  return { x: cx - (r.left + r.width / 2), y: cy - (r.top + r.height / 2) };
}
function openLightbox(ri){
  invoke("get_lightbox_list", { mode: view.mode, query: view.q }).then(function(list){
    lbList = list || [];
    lbPos = -1;
    for (var i = 0; i < lbList.length; i++){ if (lbList[i].rowIndex === ri){ lbPos = i; break; } }
    if (lbPos < 0) return;
    $("lightBk").classList.remove("hidden");
    showLb();
  }).catch(function(err){ toast("Gagal membuka pratinjau: " + String(err)); });
}
function showLb(){
  var item = lbList[lbPos]; if (!item) return;
  var kindTxt = item.kind === "exact" ? "Cocok" : item.kind === "similar" ? ("Mirip " + Math.round(item.score * 100) + "% · periksa dulu") : "Manual";
  $("lbName").textContent = item.name || "Pratinjau foto";
  $("lbFile").textContent = item.fileName;
  $("lbPath").textContent = item.fullPath || item.rel;
  var stEl = $("lbStatus");
  stEl.textContent = kindTxt;
  stEl.className = "badge lb-status " + (item.kind === "exact" ? "ok" : item.kind === "similar" ? "sim" : "man");
  $("lbConfirm").classList.toggle("hidden", item.kind !== "similar");
  resetLbZoom();
  var img = $("lbImg");
  img.dataset.fbk = "";
  img.dataset.label = item.fileName;
  img.src = previewSrc(item.photoId);
  img.alt = "Foto " + item.name;
  $("lbCount").textContent = (lbPos + 1) + " / " + lbList.length;
  $("lbPrev").disabled = lbList.length <= 1;
  $("lbNext").disabled = lbList.length <= 1;
}
function closeLightbox(){
  $("lightBk").classList.add("hidden");
  $("lbImg").removeAttribute("src");
}
function lbStep(d){
  if (lbList.length <= 1) return;
  lbPos = (lbPos + d + lbList.length) % lbList.length;
  showLb();
}

/* ---------- Event Listeners ---------- */
$("dropExcel").addEventListener("click", doPickExcel);
$("dropExcel").addEventListener("keydown", function(e){ if (e.key === "Enter" || e.key === " "){ e.preventDefault(); doPickExcel(); } });
$("dropFoto").addEventListener("click", doPickPhotoFolder);
$("dropFoto").addEventListener("keydown", function(e){ if (e.key === "Enter" || e.key === " "){ e.preventDefault(); doPickPhotoFolder(); } });
$("btnFiles").addEventListener("click", doPickPhotoFiles);

// Compact bar buttons
$("cbChangeExcel").addEventListener("click", doPickExcel);
$("cbChangeFoto").addEventListener("click", doPickPhotoFolder);
$("cbPickFiles").addEventListener("click", doPickPhotoFiles);
$("cbBtnColumns").addEventListener("click", openColModal);
$("cbSheetSel").addEventListener("change", function(){ handleSheetSwitch(this); });
$("sheetSel").addEventListener("change", function(){ handleSheetSwitch(this); });

$("btnColumns").addEventListener("click", openColModal);
$("colModalCancel").addEventListener("click", closeColModal);
$("colModalBk").addEventListener("click", function(e){ if (e.target === this) closeColModal(); });
$("colModalSave").addEventListener("click", function(){
  var nc = parseInt($("modalNameCol").value, 10) || 0;
  var dcRaw = $("modalDateCol").value;
  var dc = dcRaw === "" ? null : parseInt(dcRaw, 10);
  closeColModal();
  invoke("set_columns", { nameCol: nc, dateCol: dc }).then(function(snap){
    view.page = 1;
    applySnapshot(snap, { pulseSave: true });
    toast("Kolom diperbarui.");
  }).catch(function(err){ toast(String(err)); });
});

$("dateTplSel").addEventListener("change", function(){
  savePrefs();
  invoke("set_date_options", {
    template: this.value,
    swapDayMonth: $("chkSwapDate").checked
  }).then(function(snap){
    applySnapshot(snap, { pulseSave: true });
  }).catch(function(err){ toast(String(err)); });
});

$("chkSwapDate").addEventListener("change", function(){
  invoke("set_date_options", {
    template: $("dateTplSel").value,
    swapDayMonth: this.checked
  }).then(function(snap){
    applySnapshot(snap, { pulseSave: true });
  }.bind(this)).catch(function(err){ toast(String(err)); });
});

$("btnOpenResult").addEventListener("click", function(){
  invoke("open_merge_folder").catch(function(err){ toast(String(err)); });
});
$("btnRerun").addEventListener("click", doRerun);
$("btnRetrySave").addEventListener("click", doRerun);
$("btnAllData").addEventListener("click", openAllDataModal);

$("btnAdvToggle").addEventListener("click", function(){
  var drawer = $("advDrawer");
  var willOpen = drawer.classList.contains("hidden");
  drawer.classList.toggle("hidden", !willOpen);
  this.setAttribute("aria-expanded", willOpen ? "true" : "false");
  this.textContent = willOpen ? "Opsi lanjutan ▴" : "Opsi lanjutan ▾";
});

$("btnReset").addEventListener("click", function(){
  invoke("reset_all").then(function(snap){
    view.page = 1; view.mode = "all"; view.q = "";
    $("searchBox").value = "";
    applySnapshot(snap);
    savePrefs();
    toast("Data dibersihkan.");
  }).catch(function(err){ toast(String(err)); });
});

/* Chip tabs & table filter */
$("statChips").addEventListener("click", function(e){
  var btn = e.target.closest(".chip-tab");
  if (!btn) return;
  var chip = btn.getAttribute("data-chip");
  if (chip === "all" || view.mode === chip) setMode("all");
  else setMode(chip);
});
$("chkTodoOnly").addEventListener("change", function(){
  setMode(this.checked ? "todo" : "all");
});
$("btnClearFilter").addEventListener("click", function(){
  view.q = "";
  $("searchBox").value = "";
  setMode("all");
});
$("searchBox").addEventListener("input", debounce(function(){
  view.q = this.value;
  view.page = 1;
  syncFilterUI();
  render();
}, 160));
$("pagePrev").addEventListener("click", function(){ if (view.page > 1){ view.page--; render(); } });
$("pageNext").addEventListener("click", function(){ view.page++; render(); });

/* Table clicks */
$("tbody").addEventListener("click", function(e){
  var imgEl = e.target.closest("img[data-view]");
  if (imgEl){ openLightbox(parseInt(imgEl.getAttribute("data-view"), 10)); return; }
  var conf = e.target.closest("button[data-confirm]");
  if (conf){
    var cp = conf.getAttribute("data-confirm").split(":");
    assignPhoto(parseInt(cp[0], 10), parseInt(cp[1], 10));
    return;
  }
  var sug = e.target.closest("button[data-sug]");
  if (sug){
    e.preventDefault();
    var parts = sug.getAttribute("data-sug").split(":");
    assignPhoto(parseInt(parts[0], 10), parseInt(parts[1], 10));
    return;
  }
  var pick = e.target.closest("button[data-pick]");
  if (pick){
    openPicker(parseInt(pick.getAttribute("data-pick"), 10), pick.getAttribute("data-rname"));
    return;
  }
  var ed = e.target.closest("button[data-edit-date]");
  if (ed){
    openDateModal(
      parseInt(ed.getAttribute("data-edit-date"), 10),
      ed.getAttribute("data-rname"),
      ed.getAttribute("data-dorig"),
      ed.getAttribute("data-dfmt")
    );
    return;
  }
  var rst = e.target.closest("button[data-reset-row]");
  if (rst){
    resetRowEdits(parseInt(rst.getAttribute("data-reset-row"), 10));
  }
});

/* Picker modal events */
$("pickerSearch").addEventListener("input", debounce(function(){ renderPicker(this.value); }, 140));
$("pickerList").addEventListener("click", function(e){
  var btn = e.target.closest("button[data-pick-id]");
  if (!btn || btn.disabled) return;
  e.preventDefault();
  var pid = parseInt(btn.getAttribute("data-pick-id"), 10);
  var r = pickerRow;
  closePicker();
  assignPhoto(r, pid);
});
$("pickerUnassign").addEventListener("click", function(){
  var r = pickerRow;
  closePicker();
  assignPhoto(r, null);
});
$("pickerClose").addEventListener("click", closePicker);
$("pickerBk").addEventListener("click", function(e){ if (e.target === this) closePicker(); });

/* Date modal events */
$("dateModalSave").addEventListener("click", function(){ saveDateModal(false); });
$("dateModalReset").addEventListener("click", function(){ saveDateModal(true); });
$("dateModalCancel").addEventListener("click", closeDateModal);
$("dateModalBk").addEventListener("click", function(e){ if (e.target === this) closeDateModal(); });
$("dateModalInput").addEventListener("keydown", function(e){
  if (e.key === "Enter"){ e.preventDefault(); saveDateModal(false); }
});

/* All Data modal events */
$("allDataClose").addEventListener("click", closeAllDataModal);
$("allDataBk").addEventListener("click", function(e){ if (e.target === this) closeAllDataModal(); });
$("allDataSearch").addEventListener("input", debounce(function(){
  allDataView.q = this.value;
  allDataView.page = 1;
  renderAllDataModal();
}, 160));
$("allDataPrev").addEventListener("click", function(){ if (allDataView.page > 1){ allDataView.page--; renderAllDataModal(); } });
$("allDataNext").addEventListener("click", function(){ allDataView.page++; renderAllDataModal(); });

/* Lightbox controls */
$("lbClose").addEventListener("click", closeLightbox);
$("lbPrev").addEventListener("click", function(){ lbStep(-1); });
$("lbNext").addEventListener("click", function(){ lbStep(1); });
$("lbZoomIn").addEventListener("click", function(){ setLbZoom(lbScale * 1.3, 0, 0); });
$("lbZoomOut").addEventListener("click", function(){ setLbZoom(lbScale / 1.3, 0, 0); });
$("lbZoomFit").addEventListener("click", resetLbZoom);
var lbStageEl = $("lbStage");
lbStageEl.addEventListener("wheel", function(e){
  e.preventDefault();
  var f = lbFocal(e.clientX, e.clientY);
  setLbZoom(lbScale * (e.deltaY < 0 ? 1.15 : 1 / 1.15), f.x, f.y);
}, { passive: false });
lbStageEl.addEventListener("dblclick", function(e){
  if (lbScale > 1) resetLbZoom();
  else { var f = lbFocal(e.clientX, e.clientY); setLbZoom(2.5, f.x, f.y); }
});
var lbPtrs = {}, lbDragId = null, lbLastX = 0, lbLastY = 0, lbPinchD = 0;
lbStageEl.addEventListener("pointerdown", function(e){
  lbPtrs[e.pointerId] = { x: e.clientX, y: e.clientY };
  try { lbStageEl.setPointerCapture(e.pointerId); } catch (err) {}
  var ids = Object.keys(lbPtrs);
  if (ids.length === 2){
    var a = lbPtrs[ids[0]], b = lbPtrs[ids[1]];
    lbPinchD = Math.hypot(a.x - b.x, a.y - b.y);
    lbDragId = null;
  } else if (ids.length === 1){
    lbDragId = e.pointerId; lbLastX = e.clientX; lbLastY = e.clientY;
    if (lbScale > 1) $("lbImg").classList.add("grabbing");
  }
});
lbStageEl.addEventListener("pointermove", function(e){
  if (!lbPtrs[e.pointerId]) return;
  lbPtrs[e.pointerId] = { x: e.clientX, y: e.clientY };
  var ids = Object.keys(lbPtrs);
  if (ids.length === 2){
    var a = lbPtrs[ids[0]], b = lbPtrs[ids[1]];
    var d = Math.hypot(a.x - b.x, a.y - b.y);
    if (lbPinchD > 0 && d > 0){
      var f = lbFocal((a.x + b.x) / 2, (a.y + b.y) / 2);
      setLbZoom(lbScale * d / lbPinchD, f.x, f.y);
    }
    lbPinchD = d;
  } else if (e.pointerId === lbDragId && lbScale > 1){
    lbTx += e.clientX - lbLastX; lbTy += e.clientY - lbLastY;
    lbLastX = e.clientX; lbLastY = e.clientY;
    applyLbZoom();
  }
});
function lbPtrEnd(e){
  delete lbPtrs[e.pointerId];
  if (e.pointerId === lbDragId) lbDragId = null;
  if (Object.keys(lbPtrs).length < 2) lbPinchD = 0;
  $("lbImg").classList.remove("grabbing");
}
lbStageEl.addEventListener("pointerup", lbPtrEnd);
lbStageEl.addEventListener("pointercancel", lbPtrEnd);
lbStageEl.addEventListener("dragstart", function(e){ e.preventDefault(); });
$("lbConfirm").addEventListener("click", function(){
  var item = lbList[lbPos];
  if (!item) return;
  item.kind = "manual";
  assignPhoto(item.rowIndex, item.photoId).then(function(){
    if (view.mode === "similar" || view.mode === "todo"){
      lbList.splice(lbPos, 1);
      if (!lbList.length){ closeLightbox(); return; }
      if (lbPos >= lbList.length) lbPos = 0;
    }
    showLb();
  });
});
$("lbUnassign").addEventListener("click", function(){
  var item = lbList[lbPos];
  if (!item) return;
  assignPhoto(item.rowIndex, null).then(function(){
    lbList.splice(lbPos, 1);
    if (!lbList.length){ closeLightbox(); return; }
    if (lbPos >= lbList.length) lbPos = 0;
    showLb();
  });
});
$("lbChange").addEventListener("click", function(){
  var item = lbList[lbPos];
  closeLightbox();
  if (item) openPicker(item.rowIndex, item.name);
});
$("lightBk").addEventListener("click", function(e){ if (e.target === this) closeLightbox(); });

/* Global keyboard shortcuts */
document.addEventListener("keydown", function(e){
  var lbOpen = !$("lightBk").classList.contains("hidden");
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f"){
    if (!$("hasilSection").classList.contains("hidden") && !lbOpen
        && $("pickerBk").classList.contains("hidden")
        && $("dateModalBk").classList.contains("hidden")
        && $("colModalBk").classList.contains("hidden")
        && $("allDataBk").classList.contains("hidden")){
      e.preventDefault();
      $("searchBox").focus();
      $("searchBox").select();
    }
    return;
  }
  if (e.key === "Escape"){
    if (lbOpen) closeLightbox();
    else if (!$("pickerBk").classList.contains("hidden")) closePicker();
    else if (!$("dateModalBk").classList.contains("hidden")) closeDateModal();
    else if (!$("colModalBk").classList.contains("hidden")) closeColModal();
    else if (!$("allDataBk").classList.contains("hidden")) closeAllDataModal();
  }
  if (lbOpen){
    if (e.key === "ArrowRight") lbStep(1);
    if (e.key === "ArrowLeft") lbStep(-1);
    if (e.key === "+" || e.key === "=") setLbZoom(lbScale * 1.3, 0, 0);
    if (e.key === "-") setLbZoom(lbScale / 1.3, 0, 0);
    if (e.key === "0") resetLbZoom();
  }
});

/* Advanced drawer: placeholder, @Foto, ZIP, Save As, Copy Problem Rows */
function syncPhToBackend(pulse){
  savePrefs();
  var srcEl = document.querySelector('input[name="phsrc"]:checked');
  return invoke("set_placeholder_config", {
    enabled: $("phEnable").checked,
    source: srcEl ? srcEl.value : "builtin"
  }).then(function(snap){
    applySnapshot(snap, { pulseSave: !!pulse });
  }).catch(function(err){ toast(String(err)); });
}
$("phEnable").addEventListener("change", function(){ syncPhToBackend(true); });
document.querySelectorAll('input[name="phsrc"]').forEach(function(r){
  r.addEventListener("change", function(){ syncPhToBackend(true); });
});
$("phPickBtn").addEventListener("click", function(){
  invoke("pick_placeholder_image").then(function(snap){
    if (!snap) return;
    state.phThumbSeq++;
    applySnapshot(snap, { pulseSave: true });
    if (snap.ph && snap.ph.upload) toast("Foto pengganti: " + snap.ph.upload.name);
  }).catch(function(err){ toast(String(err)); });
});
$("phRemoveBtn").addEventListener("click", function(){
  invoke("clear_placeholder_image").then(function(snap){
    applySnapshot(snap, { pulseSave: true });
    toast("Gambar pengganti dihapus.");
  }).catch(function(err){ toast(String(err)); });
});
$("phDownloadTpl").addEventListener("click", function(){
  invoke("save_builtin_template_dialog").then(function(saved){
    if (saved) toast("Template tersimpan di " + saved);
  }).catch(function(err){ toast(String(err)); });
});
$("phCopyBtn").addEventListener("click", function(){
  invoke("save_custom_placeholder_copy_dialog").then(function(saved){
    if (saved) toast("Salinan tersimpan di " + saved);
  }).catch(function(err){ toast(String(err)); });
});

$("imgColInput").addEventListener("change", function(){
  savePrefs();
  invoke("set_img_col", { imgCol: this.value }).then(function(snap){
    $("imgColInput").value = snap.imgCol;
    applySnapshot(snap, { pulseSave: true });
  }).catch(function(err){ toast(String(err)); });
});
$("customFmtSel").addEventListener("change", savePrefs);

$("btnSaveAs").addEventListener("click", function(){
  invoke("export_data_merge_dialog", { opts: collectExportOptions() }).then(function(res){
    if (!res) return;
    var extra = res.notes && res.notes.length ? (" " + res.notes.join(" ")) : "";
    toast("Salinan tersimpan di " + res.savedPath + "." + extra);
  }).catch(function(err){ toast(String(err)); });
});

var zipLoader = null;
function doExportZip(){
  if (state.busyZip) return;
  state.busyZip = true;
  $("btnZip").disabled = true;
  $("btnQuickZip").disabled = true;
  zipLoader = showLoader("zipLoading", "Menyiapkan paket ZIP…");
  invoke("export_zip_dialog", { opts: collectExportOptions() }).then(function(res){
    state.busyZip = false;
    $("btnZip").disabled = false;
    $("btnQuickZip").disabled = false;
    clearLoader("zipLoading"); zipLoader = null;
    if (!res) return;
    toast("Paket ZIP (" + res.fileCount + " foto + Data Merge) tersimpan di " + res.savedPath);
  }).catch(function(err){
    state.busyZip = false;
    $("btnZip").disabled = false;
    $("btnQuickZip").disabled = false;
    clearLoader("zipLoading"); zipLoader = null;
    toast("Gagal membuat ZIP: " + String(err));
  });
}
$("btnZip").addEventListener("click", doExportZip);
$("btnQuickZip").addEventListener("click", doExportZip);

function fallbackCopy(txt){
  var ta = document.createElement("textarea");
  ta.value = txt; ta.style.position = "fixed"; ta.style.opacity = "0";
  document.body.appendChild(ta); ta.select();
  try { document.execCommand("copy"); } catch (e) {}
  ta.remove();
}
$("btnCopyMiss").addEventListener("click", function(){
  invoke("get_problem_rows_tsv").then(function(res){
    if (!res){ toast("Semua data & tanggal sudah bersih."); return; }
    function done(){ toast(res.count + " baris bermasalah tersalin. Tempel ke Excel/Sheets."); }
    if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(res.text).then(done, function(){ fallbackCopy(res.text); done(); });
    else { fallbackCopy(res.text); done(); }
  }).catch(function(err){ toast(String(err)); });
});

/* Fallback thumbnail untuk PSD / TIF yang belum bisa didekode preview */
document.addEventListener("error", function(e){
  var t = e.target;
  if (!t || t.tagName !== "IMG" || t.dataset.fbk) return;
  if (t.id === "phUploadPrev" || t.id === "phBuiltinPrev") return;
  t.dataset.fbk = "1";
  t.src = photoInitialSvg(t.dataset.label || "?");
}, true);

/* ---------- Progress Events & Full-Window Drag-and-Drop ---------- */
if (tauriEvent){
  tauriEvent.listen("match-progress", function(ev){
    var p = ev.payload || {};
    if (!p.total) return;
    clearTimeout(procBarHideTimer);
    var pct = Math.round((p.done / p.total) * 100);
    $("procBar").classList.remove("hidden");
    $("procBar").firstElementChild.style.width = pct + "%";
    if (p.done >= p.total){
      procBarHideTimer = setTimeout(function(){ $("procBar").classList.add("hidden"); }, 320);
    }
  });
  tauriEvent.listen("zip-progress", function(ev){
    var p = ev.payload || {};
    if (zipLoader && p.total){
      zipLoader.setLabel("Membungkus paket ZIP · " + p.done + "/" + p.total + " foto");
    }
  });
}

if (tauriWebview && tauriWebview.getCurrentWebview){
  var DATA_EXT = { xlsx: 1, xls: 1, xlsm: 1, csv: 1, txt: 1 };
  function extOfPath(p){
    var i = p.lastIndexOf("."); return i > 0 ? p.slice(i + 1).toLowerCase() : "";
  }
  function setDragOverlay(on){
    $("dropOverlay").classList.toggle("hidden", !on);
  }
  tauriWebview.getCurrentWebview().onDragDropEvent(function(event){
    var p = event.payload;
    if (!p) return;
    if (p.type === "over" || p.type === "enter"){
      setDragOverlay(true);
    } else if (p.type === "leave"){
      setDragOverlay(false);
    } else if (p.type === "drop"){
      setDragOverlay(false);
      var paths = p.paths || [];
      if (!paths.length) return;
      var dataPaths = paths.filter(function(fp){ return !!DATA_EXT[extOfPath(fp)]; });
      var otherPaths = paths.filter(function(fp){ return !DATA_EXT[extOfPath(fp)]; });
      if (dataPaths.length > 1){
        toast("Beberapa file data dijatuhkan — memuat file pertama: " + dataPaths[0].split(/[\\/]/).pop());
      }
      if (dataPaths.length && otherPaths.length){
        doLoadExcelPath(dataPaths[0]).then(function(){ doLoadPhotoPaths(otherPaths); });
      } else if (dataPaths.length){
        doLoadExcelPath(dataPaths[0]);
      } else if (otherPaths.length){
        doLoadPhotoPaths(otherPaths);
      }
    }
  });
}

/* ---------- Eye Tracker Mascot ---------- */
if (window.EyeTracker && $("eyeTracker")){
  EyeTracker.mount($("eyeTracker"), {
    size: 38, shape: "Cube", eyes: "Slant",
    follow: 60, bounce: 30, within: "body"
  });
}

/* ---------- Startup Init ---------- */
(function initApp(){
  var prefs = loadPrefs();
  if (typeof prefs.imgCol === "string" && prefs.imgCol.trim()){
    $("imgColInput").value = prefs.imgCol;
  }
  if (prefs.customFmt === "csv" || prefs.customFmt === "txt"){
    $("customFmtSel").value = prefs.customFmt;
  }
  if (prefs.phSource === "upload" || prefs.phSource === "builtin"){
    document.querySelectorAll('input[name="phsrc"]').forEach(function(r){
      r.checked = (r.value === prefs.phSource);
    });
    state.ph.source = prefs.phSource;
  }
  // Only restore phEnable=true when builtin template is selected (upload file path isn't persisted)
  var restoreEnabled = (state.ph.source === "builtin") && (prefs.phEnable === true);
  $("phEnable").checked = restoreEnabled;
  state.ph.enabled = restoreEnabled;
  updatePhUI();

  if (!invoke) return;
  invoke("get_date_templates").then(function(list){
    var sel = $("dateTplSel");
    sel.innerHTML = (list || []).map(function(opt){
      return '<option value="' + esc(opt.id) + '">' + esc(opt.label) + "</option>";
    }).join("");
    var savedTpl = typeof prefs.dateTemplate === "string" ? prefs.dateTemplate : "";
    sel.value = savedTpl;
    return invoke("set_date_options", { template: sel.value, swapDayMonth: false })
      .then(function(){
        return invoke("set_img_col", { imgCol: $("imgColInput").value });
      })
      .then(function(){
        return invoke("set_placeholder_config", { enabled: restoreEnabled, source: state.ph.source });
      });
  }).then(function(snap){
    if (snap) applySnapshot(snap);
  }).catch(function(){});
})();
