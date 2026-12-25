(() => {
  const app = document.getElementById('app');
  const toggle = document.getElementById('toggleSidebar');
  const sidebar = document.getElementById('sidebar');
  const key = 'madar_sidebar_collapsed';

  if (!app || !toggle || !sidebar) return;

  const read = () => {
    try { return localStorage.getItem(key) === '1'; } catch { return false; }
  };
  const write = (value) => {
    try { localStorage.setItem(key, value ? '1' : '0'); } catch { /* ignore */ }
  };
  const apply = (collapsed) => {
    app.classList.toggle('is-collapsed', collapsed);
    document.documentElement.classList.toggle('madar-collapsed', collapsed);
    toggle.setAttribute('aria-expanded', collapsed ? 'false' : 'true');
    toggle.setAttribute('aria-label', collapsed ? 'Open sidebar' : 'Close sidebar');
  };

  apply(read());

  toggle.addEventListener('click', (e) => {
    e.preventDefault();
    e.stopPropagation();
    const next = !app.classList.contains('is-collapsed');
    apply(next);
    write(next);
  });

  // Auto-close only on small screens (overlay mode) and never persist it:
  // on desktop the sidebar stays where the user put it until the toggle.
  document.addEventListener('click', (e) => {
    if (window.innerWidth > 900 || app.classList.contains('is-collapsed')) return;
    const target = e.target;
    if (sidebar.contains(target)) return;
    apply(true);
  });

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && window.innerWidth <= 900 && !app.classList.contains('is-collapsed')) {
      apply(true);
    }
  });

  function getCookie(name) {
    const v = `; ${document.cookie}`;
    const parts = v.split(`; ${name}=`);
    if (parts.length === 2) return parts.pop().split(';').shift();
    return '';
  }

  async function postJSON(url, payload) {
    const res = await fetch(url, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'X-CSRFToken': getCookie('csrftoken'),
        'Accept': 'application/json',
      },
      body: JSON.stringify(payload),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || !data.ok) {
      throw new Error((data && data.error) || `Request failed (${res.status})`);
    }
    return data;
  }

  // --- Model status (Messages / Model Panel / Fast A&Q) ---
  const statusPill = document.getElementById('modelStatusPill');
  async function refreshModelStatus() {
    if (!statusPill) return;
    try {
      const res = await fetch('/api/model-status/', { headers: { 'Accept': 'application/json' } });
      const data = await res.json();
      if (data && data.ok && data.core && data.core.llama_ready) {
        statusPill.textContent = 'Model ready';
        statusPill.classList.add('is-ready');
        statusPill.classList.remove('is-error');
      } else if (data && data.ok && data.core) {
        statusPill.textContent = 'Core online / model loading';
        statusPill.classList.remove('is-ready');
        statusPill.classList.remove('is-error');
      } else {
        statusPill.textContent = 'Core offline';
        statusPill.classList.remove('is-ready');
        statusPill.classList.add('is-error');
      }
    } catch {
      statusPill.textContent = 'Core offline';
      statusPill.classList.remove('is-ready');
      statusPill.classList.add('is-error');
    }
  }
  if (statusPill) {
    refreshModelStatus();
    setInterval(refreshModelStatus, 8000);
  }

  // --- Messages chat (grounded RAG) ---
  const chatForm = document.getElementById('chatForm');
  const chatInput = document.getElementById('chatInput');
  const chatBody = document.getElementById('chatBody');
  const sendBtn = document.getElementById('chatSend');

  function scrollChat() {
    if (!chatBody) return;
    chatBody.scrollTop = chatBody.scrollHeight;
  }

  function addMessage(text, who, sources) {
    if (!chatBody) return;
    const row = document.createElement('div');
    row.className = `msg-row ${who === 'out' ? 'msg-row-out' : 'msg-row-in'}`;

    if (who !== 'out') {
      const avatar = document.createElement('div');
      avatar.className = 'msg-avatar';
      avatar.textContent = 'M';
      avatar.setAttribute('aria-hidden', 'true');
      row.appendChild(avatar);
    }

    const bubble = document.createElement('div');
    bubble.className = 'msg-bubble';
    const p = document.createElement('p');
    p.className = 'msg-text';
    p.textContent = text;
    const t = document.createElement('span');
    t.className = 'msg-time';
    t.textContent = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    bubble.appendChild(p);

    if (sources && sources.length) {
      const wrap = document.createElement('div');
      wrap.className = 'kb-sources';
      sources.forEach((s) => {
        const tag = document.createElement('span');
        tag.className = 'kb-source-tag';
        const loc = [s.chapter, s.heading, s.page_number ? `p.${s.page_number}` : ''].filter(Boolean).join(', ');
        tag.textContent = `[${s.index}] ${s.title}${loc ? ' · ' + loc : ''}`;
        wrap.appendChild(tag);
      });
      bubble.appendChild(wrap);
    }

    bubble.appendChild(t);
    row.appendChild(bubble);
    chatBody.appendChild(row);
    scrollChat();
  }

  async function sendChat(message) {
    const data = await postJSON('/api/chat/', { message });
    return { reply: data.reply || '', sources: data.sources || [] };
  }

  if (chatForm && chatInput && chatBody) {
    chatForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      const message = (chatInput.value || '').trim();
      if (!message) return;

      addMessage(message, 'out');
      chatInput.value = '';
      chatInput.focus();

      const pending = document.createElement('div');
      pending.className = 'msg-row msg-row-in';
      pending.innerHTML = '<div class="msg-avatar" aria-hidden="true">M</div><div class="msg-bubble"><p class="msg-text">...</p><span class="msg-time">typing</span></div>';
      chatBody.appendChild(pending);
      scrollChat();

      if (sendBtn) sendBtn.disabled = true;
      chatInput.disabled = true;
      try {
        const { reply, sources } = await sendChat(message);
        pending.remove();
        addMessage(reply || '(empty response)', 'in', sources);
        refreshModelStatus();
      } catch (err) {
        pending.remove();
        addMessage(`Error: ${err.message || err}`, 'in');
        refreshModelStatus();
      } finally {
        if (sendBtn) sendBtn.disabled = false;
        chatInput.disabled = false;
        chatInput.focus();
      }
    });
  }

  // --- Model Panel tabs ---
  const tabButtons = Array.from(document.querySelectorAll('.tab-btn[data-tab]'));
  const tabPanels = Array.from(document.querySelectorAll('.tab-panel[data-tab-panel]'));
  function activateTab(name) {
    tabButtons.forEach((btn) => {
      const active = btn.dataset.tab === name;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-selected', active ? 'true' : 'false');
    });
    tabPanels.forEach((panel) => {
      const active = panel.dataset.tabPanel === name;
      panel.classList.toggle('is-active', active);
      panel.hidden = !active;
    });
    try { localStorage.setItem('madar_model_panel_tab', name); } catch { /* ignore */ }
  }
  if (tabButtons.length && tabPanels.length) {
    tabButtons.forEach((btn) => btn.addEventListener('click', () => activateTab(btn.dataset.tab)));
    let savedTab = 'model-settings';
    try { savedTab = localStorage.getItem('madar_model_panel_tab') || 'model-settings'; } catch { /* ignore */ }
    activateTab(tabPanels.some((p) => p.dataset.tabPanel === savedTab) ? savedTab : 'model-settings');
  }

  // --- Model settings (Rust core) ---
  const settingsForm = document.getElementById('modelSettingsForm');
  const settingsNote = document.getElementById('settingsNote');
  const settingsMap = [
    'model_path', 'llama_server_exe', 'llama_host', 'llama_port', 'core_host', 'core_port', 'ctx_size',
    'max_context_tokens', 'chat_timeout_secs', 'health_timeout_secs', 'n_gpu_layers', 'threads', 'temperature', 'max_tokens', 'system_prompt'
  ];

  async function loadSettings() {
    if (!settingsForm) return;
    try {
      const res = await fetch('/api/model-settings/', { headers: { 'Accept': 'application/json' } });
      const data = await res.json();
      if (!data.ok) throw new Error(data.error || 'Failed to load settings');
      const s = data.settings || {};
      settingsMap.forEach((k) => {
        const el = document.getElementById('set_' + k);
        if (el && s[k] !== undefined && s[k] !== null) el.value = s[k];
      });
      if (settingsNote) settingsNote.textContent = 'Settings loaded from Rust model core.';
    } catch (err) {
      if (settingsNote) settingsNote.textContent = 'Could not load settings: ' + (err.message || err);
    }
  }

  async function saveSettings(e) {
    e.preventDefault();
    if (!settingsForm) return;
    const payload = {};
    settingsMap.forEach((k) => {
      const el = document.getElementById('set_' + k);
      if (!el) return;
      const v = el.value;
      payload[k] = el.type === 'number' ? (v === '' ? 0 : Number(v)) : v;
    });
    if (settingsNote) settingsNote.textContent = 'Saving...';
    try {
      await postJSON('/api/model-settings/', payload);
      if (settingsNote) settingsNote.textContent = 'Saved. Rust core will use these settings.';
      refreshModelStatus();
    } catch (err) {
      if (settingsNote) settingsNote.textContent = 'Save error: ' + (err.message || err);
    }
  }

  if (settingsForm) {
    loadSettings();
    settingsForm.addEventListener('submit', saveSettings);
  }

  // --- Model Evolution status (read-only; staff-gated Django proxy) ---
  const evolutionNote = document.getElementById('evolutionNote');
  const evolutionGates = document.getElementById('evolutionGates');
  const evolutionVersions = document.getElementById('evolutionVersions');
  const refreshEvolutionBtn = document.getElementById('refreshEvolutionBtn');
  function evolutionCell(text) {
    const td = document.createElement('td');
    td.textContent = (text === null || text === undefined || text === '') ? '—' : String(text);
    return td;
  }
  async function loadEvolutionStatus() {
    if (!evolutionVersions) return;
    if (evolutionNote) evolutionNote.textContent = 'Loading...';
    try {
      const res = await fetch('/api/model-evolution/status/', { headers: { 'Accept': 'application/json' } });
      const data = await res.json();
      if (!res.ok || !data.ok) throw new Error(data.error || ('HTTP ' + res.status));
      const fillMix = (prefix, mix) => {
        if (!mix) return;
        const set = (id, v) => { const el = document.getElementById(id); if (el && v !== undefined && v !== null) el.value = v; };
        // Wire format of LanguageMix::json() is {"fa-AF":…,"en":…,"ar":…}.
        set(prefix + 'Fa', mix['fa-AF'] ?? mix.fa_af_ppm);
        set(prefix + 'En', mix.en ?? mix.en_ppm);
        set(prefix + 'Ar', mix.ar ?? mix.ar_ppm);
      };
      fillMix('evoWeekly', data.config && data.config.weekly_lang_mix);
      fillMix('evoNightly', data.config && data.config.nightly_lang_mix);
      const cfg = data.config || {};
      const setVal = (id, v) => { const el = document.getElementById(id); if (el && v !== undefined && v !== null) el.value = v; };
      const evoEnabledEl = document.getElementById('evoEnabled');
      if (evoEnabledEl && typeof cfg.enabled === 'boolean') evoEnabledEl.checked = cfg.enabled;
      setVal('evoMinIdleSecs', cfg.min_idle_secs);
      setVal('evoMaxGpuMb', cfg.max_gpu_mem_used_mb);
      setVal('evoLoraRank', cfg.nightly_lora_rank);
      setVal('evoLoraAlpha', cfg.nightly_lora_alpha);
      setVal('evoNightlyMin', cfg.nightly_min_samples);
      setVal('evoWeeklyMin', cfg.weekly_min_samples);
      setVal('evoWeeklyInterval', cfg.weekly_interval_secs);
      setVal('evoSafetensorsDir', cfg.safetensors_dir);
      setVal('evoGgufDir', cfg.gguf_dir);
      setVal('evoBaseModel', cfg.base_model);
      if (evolutionGates) {
        evolutionGates.textContent = '';
        ['weekly_books', 'nightly_experience'].forEach((track) => {
          const gate = (data.gates || {})[track] || {};
          const reasons = Array.isArray(gate.reasons) && gate.reasons.length ? gate.reasons.join(', ') : 'none';
          const line = document.createElement('div');
          line.textContent = track + ': ' + (gate.allowed ? 'ALLOWED' : 'not allowed')
            + ' (reasons: ' + reasons + ')'
            + ' · active chats ' + (gate.active_chats ?? '—')
            + ' · idle ' + (gate.idle_secs ?? '—') + 's'
            + ' · new samples ' + (gate.new_samples ?? '—') + '/' + (gate.minimum_samples ?? '—')
            + ' · GPU ' + (gate.gpu_mem_used_mb ?? 'unknown') + '/' + (gate.gpu_mem_total_mb ?? '?') + ' MB';
          evolutionGates.appendChild(line);
        });
        const reasoningNote = document.createElement('div');
        reasoningNote.textContent = 'Nightly rows contain a reasoning path only when the approved source record provides one; plain Q/A rows are never presented as reasoning.';
        evolutionGates.appendChild(reasoningNote);
      }
      evolutionVersions.textContent = '';
      const versions = Array.isArray(data.versions) ? data.versions : [];
      if (!versions.length) {
        const p = document.createElement('p');
        p.className = 'settings-note';
        p.textContent = 'No model versions registered yet.';
        evolutionVersions.appendChild(p);
      } else {
        const wrap = document.createElement('div');
        wrap.className = 'kb-table-wrap';
        const table = document.createElement('table');
        table.className = 'kb-table';
        const head = document.createElement('tr');
        ['Version', 'Track', 'Status', 'Samples', 'Eval ppm', 'Reasoning ppm', 'Parent', 'Created'].forEach((label) => {
          const th = document.createElement('th');
          th.textContent = label;
          head.appendChild(th);
        });
        const thead = document.createElement('thead');
        thead.appendChild(head);
        table.appendChild(thead);
        const tbody = document.createElement('tbody');
        versions.forEach((v) => {
          const tr = document.createElement('tr');
          [v.version_tag, v.track, v.status, v.sample_count, v.eval_score_ppm, v.reasoning_score_ppm, v.parent_version_tag, v.created_at]
            .forEach((value) => tr.appendChild(evolutionCell(value)));
          tbody.appendChild(tr);
        });
        table.appendChild(tbody);
        wrap.appendChild(table);
        evolutionVersions.appendChild(wrap);
      }
      if (evolutionNote) evolutionNote.textContent = 'Loaded from Rust core. Chat model switching remains manual only.';
    } catch (err) {
      if (evolutionNote) evolutionNote.textContent = 'Could not load evolution status: ' + (err.message || err);
    }
  }
  if (refreshEvolutionBtn) refreshEvolutionBtn.addEventListener('click', loadEvolutionStatus);
  const evolutionTabBtn = document.getElementById('tabEvolution');
  if (evolutionTabBtn) evolutionTabBtn.addEventListener('click', loadEvolutionStatus);
  if (evolutionVersions && !document.getElementById('tabPanelEvolution')?.hidden) loadEvolutionStatus();

  // --- Per-track target language mix (staff-gated; Rust validates + persists) ---
  const evolutionLangForm = document.getElementById('evolutionLangForm');
  const evolutionLangNote = document.getElementById('evolutionLangNote');
  if (evolutionLangForm) {
    evolutionLangForm.addEventListener('submit', async (event) => {
      event.preventDefault();
      const track = event.submitter && event.submitter.dataset ? event.submitter.dataset.track : '';
      const prefix = track === 'weekly_books' ? 'evoWeekly' : 'evoNightly';
      const read = (suffix) => Number(document.getElementById(prefix + suffix).value);
      const payload = { track, lang_fa_af_ppm: read('Fa'), lang_en_ppm: read('En'), lang_ar_ppm: read('Ar') };
      if (evolutionLangNote) evolutionLangNote.textContent = 'Saving...';
      try {
        await postJSON('/api/model-evolution/settings/', payload);
        if (evolutionLangNote) evolutionLangNote.textContent = 'Saved ' + track + ' target.';
        loadEvolutionStatus();
      } catch (err) {
        if (evolutionLangNote) evolutionLangNote.textContent = 'Save failed: ' + (err.message || err);
      }
    });
  }

  // --- Evolution gate & training scalar settings (staff-gated) ---
  const evolutionScalarsForm = document.getElementById('evolutionScalarsForm');
  const evolutionScalarsNote = document.getElementById('evolutionScalarsNote');
  if (evolutionScalarsForm) {
    evolutionScalarsForm.addEventListener('submit', async (event) => {
      event.preventDefault();
      const num = (id) => Number(document.getElementById(id).value);
      const text = (id) => document.getElementById(id).value;
      const payload = {
        enabled: document.getElementById('evoEnabled').checked,
        min_idle_secs: num('evoMinIdleSecs'),
        max_gpu_mem_used_mb: num('evoMaxGpuMb'),
        nightly_lora_rank: num('evoLoraRank'),
        nightly_lora_alpha: num('evoLoraAlpha'),
        nightly_min_samples: num('evoNightlyMin'),
        weekly_min_samples: num('evoWeeklyMin'),
        weekly_interval_secs: num('evoWeeklyInterval'),
        safetensors_dir: text('evoSafetensorsDir'),
        gguf_dir: text('evoGgufDir'),
        base_model: text('evoBaseModel'),
      };
      if (evolutionScalarsNote) evolutionScalarsNote.textContent = 'Saving...';
      try {
        await postJSON('/api/model-evolution/settings/', payload);
        if (evolutionScalarsNote) evolutionScalarsNote.textContent = 'Saved evolution settings.';
        loadEvolutionStatus();
      } catch (err) {
        if (evolutionScalarsNote) evolutionScalarsNote.textContent = 'Save failed: ' + (err.message || err);
      }
    });
  }

  // --- Governed export of new samples (gate-checked in the Rust core) ---
  const evolutionExportNote = document.getElementById('evolutionExportNote');
  const runEvolutionExport = async (track) => {
    if (evolutionExportNote) evolutionExportNote.textContent = 'Exporting ' + track + '...';
    try {
      const data = await postJSON('/api/model-evolution/export/', { track });
      if (evolutionExportNote) evolutionExportNote.textContent = 'Exported ' + track + ' → ' + data.job_dir + ' (' + ((data.stats && data.stats.sample_count) ?? '?') + ' samples). Use this job directory with run_training.py.';
      loadEvolutionStatus();
    } catch (err) {
      if (evolutionExportNote) evolutionExportNote.textContent = 'Export refused/failed: ' + (err.message || err) + ' — current gate reasons are shown above.';
      loadEvolutionStatus();
    }
  };
  const exportWeeklyBtn = document.getElementById('exportWeeklyBtn');
  if (exportWeeklyBtn) exportWeeklyBtn.addEventListener('click', () => runEvolutionExport('weekly_books'));
  const exportNightlyBtn = document.getElementById('exportNightlyBtn');
  if (exportNightlyBtn) exportNightlyBtn.addEventListener('click', () => runEvolutionExport('nightly_experience'));

  // --- Knowledge Base settings (DB) ---
  const kbSettingsForm = document.getElementById('kbSettingsForm');
  const kbSettingsNote = document.getElementById('kbSettingsNote');
  const kbIndexInfo = document.getElementById('kbIndexInfo');
  const kbSettingsMap = [
    'embedding_model', 'embedding_model_path', 'embedding_model_id', 'embedding_version', 'chunk_size', 'chunk_overlap',
    'top_k', 'min_score', 'search_method', 'rerank_enabled', 'rerank_model',
    'max_workers', 'background_processing', 'max_file_size_mb', 'batch_size', 'index_kind',
    'auto_index_on_upload', 'rebuild_index_on_settings_change', 'index_format'
  ];

  const kbDisplay = (value) => value === undefined || value === null || value === '' ? '—' : String(value);
  const kbVersion = (value) => kbDisplay(value) === '—' ? '—' : `v${value}`;

  function applyKbSettings(s) {
    kbSettingsMap.forEach((k) => {
      const el = document.getElementById('kb_' + k);
      if (!el || s[k] === undefined || s[k] === null) return;
      if (el.type === 'checkbox') el.checked = Boolean(s[k]);
      else el.value = s[k];
    });
    if (kbIndexInfo) kbIndexInfo.textContent = `Version ${kbDisplay(s.index_version)} · format ${kbDisplay(s.index_format ?? s.index_kind)}`;
  }

  async function loadKbSettings() {
    if (!kbSettingsForm) return;
    try {
      const res = await fetch('/api/kb-settings/', { headers: { 'Accept': 'application/json' } });
      const data = await res.json();
      if (!data.ok) throw new Error(data.error || 'Failed to load KB settings');
      applyKbSettings(data.settings || {});
      if (kbSettingsNote) kbSettingsNote.textContent = data.settings?.reindex_required ? 'Re-index all affected books before searching.' : 'Settings loaded from database; the pipeline uses these values.';
    } catch (err) {
      if (kbSettingsNote) kbSettingsNote.textContent = 'Load error: ' + (err.message || err);
    }
  }

  function collectKbSettings() {
    const payload = {};
    kbSettingsMap.forEach((k) => {
      const el = document.getElementById('kb_' + k);
      if (!el) return;
      if (el.type === 'checkbox') payload[k] = el.checked;
      else if (el.type === 'number') payload[k] = el.value === '' ? 0 : Number(el.value);
      else payload[k] = el.value;
    });
    return payload;
  }

  if (kbSettingsForm) {
    loadKbSettings();
    kbSettingsForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      if (kbSettingsNote) kbSettingsNote.textContent = 'Saving...';
      try {
        const data = await postJSON('/api/kb-settings/', collectKbSettings());
        applyKbSettings(data.settings || {});
        if (kbSettingsNote) {
          kbSettingsNote.textContent = data.reindex_required ? data.message : 'Saved to database.' + (data.rebuilt ? ` Index rebuilt to v${data.rebuilt.index_version} (${data.rebuilt.chunk_count} chunks).` : '');
        }
      } catch (err) {
        if (kbSettingsNote) kbSettingsNote.textContent = 'Save error: ' + (err.message || err);
      }
    });

    const rebuildBtn = document.getElementById('rebuildIndexBtn');
    if (rebuildBtn) {
      rebuildBtn.addEventListener('click', async () => {
        rebuildBtn.disabled = true;
        if (kbSettingsNote) kbSettingsNote.textContent = 'Rebuilding index...';
        try {
          const data = await postJSON('/api/kb/rebuild-index/', {});
          if (kbSettingsNote) kbSettingsNote.textContent = `Index rebuilt to v${data.index_version} (${data.chunk_count} chunks).`;
          if (kbIndexInfo) kbIndexInfo.textContent = `Version ${data.index_version}`;
        } catch (err) {
          if (kbSettingsNote) kbSettingsNote.textContent = 'Rebuild error: ' + (err.message || err);
        } finally {
          rebuildBtn.disabled = false;
        }
      });
    }
  }

  // --- Knowledge Base resource management ---
  const kbUploadForm = document.getElementById('kbUploadForm');
  const kbUploadNote = document.getElementById('kbUploadNote');
  const kbUploadBtn = document.getElementById('kbUploadBtn');
  const kbResourcesBody = document.getElementById('kbResourcesBody');
  const kbCount = document.getElementById('kbCount');
  const kbIndexPill = document.getElementById('kbIndexPill');
  const kbLogList = document.getElementById('kbLogList');
  const kbEditDialog = document.getElementById('kbEditDialog');
  const kbEditForm = document.getElementById('kbEditForm');

  function formatBytes(n) {
    if (n < 1024) return `${n} B`;
    if (n < 1048576) return `${(n / 1024).toFixed(1)} KB`;
    return `${(n / 1048576).toFixed(2)} MB`;
  }

  function statusClass(status) {
    return status === 'indexed' || status === 'valid' ? 'kb-status-indexed'
      : status === 'failed' ? 'kb-status-failed'
      : status === 'stale' ? 'kb-status-stale' : '';
  }

  function renderResources(resources, indexInfo, validity) {
    if (kbIndexPill && indexInfo) {
      kbIndexPill.textContent = `Index ${kbVersion(indexInfo.version)}${indexInfo.chunks !== undefined ? ` · ${indexInfo.chunks} chunk(s)` : ''}`;
    }
    if (kbCount) kbCount.textContent = `${resources.length} item(s) · index ${kbVersion(indexInfo?.version)}`;
    if (!kbResourcesBody) return;
    kbResourcesBody.innerHTML = '';
    if (!resources.length) {
      const tr = document.createElement('tr');
      tr.innerHTML = '<td colspan="9" class="kb-empty">No resources yet. Upload a scientific file above.</td>';
      kbResourcesBody.appendChild(tr);
      return;
    }
    resources.forEach((r) => {
      const tr = document.createElement('tr');
      tr.dataset.resourceId = r.id;
      const cell = (html) => { const td = document.createElement('td'); td.innerHTML = html; return td; };
      const catLabel = { article: 'Article', book: 'Book', thesis: 'Thesis', report: 'Report', document: 'Document', other: 'Other' }[r.category] || kbDisplay(r.category);
      const langLabel = { fa: 'Persian', en: 'English', ar: 'Arabic', other: 'Other' }[r.language] || kbDisplay(r.language);
      const statusLabel = { uploaded: 'Uploaded', extracting: 'Extracting', extracted: 'Extracted', processing: 'Processing', indexed: 'Indexed', failed: 'Failed' }[r.status] || r.status;
      tr.appendChild(cell(`<div class="kb-title"></div><div class="kb-subline"></div>${r.error_message ? '<div class="kb-error"></div>' : ''}`));
      tr.children[0].querySelector('.kb-title').textContent = r.title;
      tr.children[0].querySelector('.kb-subline').textContent = [r.author, r.subject].filter(Boolean).join(' · ');
      if (r.error_message) tr.children[0].querySelector('.kb-error').textContent = r.error_message;
      const catCell = cell('<span class="kb-cat"></span>');
      catCell.firstChild.textContent = catLabel; tr.appendChild(catCell);
      const langCell = cell(''); langCell.textContent = `${langLabel}${r.edition ? ' · ' + r.edition : ''}`; tr.appendChild(langCell);
      const fileCell = cell(''); fileCell.className = 'kb-mono'; fileCell.textContent = r.original_filename; tr.appendChild(fileCell);
      tr.appendChild(cell(formatBytes(r.file_size)));
      tr.appendChild(cell(`<span class="kb-status ${statusClass(r.status)}">${statusLabel}</span><div class="kb-subline">${kbVersion(r.index_version)}</div>`));
      tr.appendChild(cell(`${r.page_count || 0} / ${r.chapter_count || 0} / ${r.chunk_count || 0}`));
      const activeTd = document.createElement('td');
      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.className = 'kb-active-toggle';
      cb.dataset.id = r.id;
      cb.checked = r.is_active === true;
      cb.disabled = typeof r.is_active !== 'boolean';
      activeTd.appendChild(cb);
      tr.appendChild(activeTd);
      const act = cell(''); act.className = 'kb-actions';
      ['edit', 'reprocess', 'delete'].forEach((action) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'kb-action-btn' + (action === 'delete' ? ' kb-action-danger' : '');
        b.dataset.action = action;
        b.dataset.id = r.id;
        b.textContent = action[0].toUpperCase() + action.slice(1);
        act.appendChild(b);
      });
      tr.appendChild(act);
      kbResourcesBody.appendChild(tr);
    });
    if (validity && kbCount) {
      kbCount.textContent += ` · ${validity.stale_answers} answer(s) / ${validity.stale_packs} pack(s) need review`;
    }
  }

  async function refreshResources() {
    try {
      const res = await fetch('/api/kb/resources/', { headers: { 'Accept': 'application/json' } });
      const data = await res.json();
      if (data.ok) renderResources(data.resources || [], data.index, data.validity);
    } catch { /* keep last state */ }
    if (kbLogList) {
      try {
        const res = await fetch('/api/kb/logs/', { headers: { 'Accept': 'application/json' } });
        const data = await res.json();
        if (data.ok && data.logs) {
          kbLogList.innerHTML = '';
          data.logs.slice(0, 30).forEach((log) => {
            const row = document.createElement('div');
            row.className = 'kb-log-row';
            const action = document.createElement('span');
            action.className = 'kb-log-action';
            action.textContent = log.action;
            const msg = document.createElement('span');
            msg.textContent = log.message || '';
            row.appendChild(action);
            row.appendChild(msg);
            kbLogList.appendChild(row);
          });
        }
      } catch { /* ignore */ }
    }
  }

  if (kbUploadForm) {
    refreshResources();
    setInterval(refreshResources, 6000);
    kbUploadForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      if (!kbUploadBtn) return;
      const fd = new FormData(kbUploadForm);
      kbUploadBtn.disabled = true;
      if (kbUploadNote) kbUploadNote.textContent = 'Uploading & processing...';
      try {
        const res = await fetch('/api/kb/upload/', {
          method: 'POST',
          headers: { 'X-CSRFToken': getCookie('csrftoken'), 'Accept': 'application/json' },
          body: fd,
        });
        const data = await res.json().catch(() => ({}));
        if (!res.ok || !data.ok) throw new Error((data && data.error) || 'Upload failed');
        kbUploadForm.reset();
        if (kbUploadNote) {
          const count = (data.uploaded || []).length;
          const errText = (data.errors || []).length ? ` Warnings: ${data.errors.join('; ')}` : '';
          const mode = data.processing?.background_processing;
          const processing = mode === true ? ' Processing in background.' : mode === false ? ' Processing synchronously.' : '';
          kbUploadNote.textContent = `Uploaded ${count} resource(s).${processing}${errText}`;
        }
        await refreshResources();
      } catch (err) {
        if (kbUploadNote) kbUploadNote.textContent = 'Upload error: ' + (err.message || err);
      } finally {
        kbUploadBtn.disabled = false;
      }
    });

    kbResourcesBody.addEventListener('click', async (e) => {
      const btn = e.target.closest('.kb-action-btn');
      if (!btn) return;
      const { action, id } = btn.dataset;
      if (action === 'edit' && kbEditDialog && kbEditForm) {
        const row = btn.closest('tr');
        const res = await fetch('/api/kb/resources/', { headers: { 'Accept': 'application/json' } });
        const data = await res.json().catch(() => ({}));
        const r = (data.resources || []).find((x) => x.id === id);
        if (!r) return;
        document.getElementById('editTitle').value = r.title || '';
        document.getElementById('editAuthor').value = r.author || '';
        document.getElementById('editLanguage').value = r.language || 'fa';
        document.getElementById('editSubject').value = r.subject || '';
        document.getElementById('editEdition').value = r.edition || '';
        document.getElementById('editCategory').value = r.category || 'book';
        kbEditDialog.dataset.resourceId = id;
        kbEditDialog.showModal();
        return;
      }
      if (action === 'reprocess') {
        btn.disabled = true;
        try {
          await postJSON(`/api/kb/resources/${id}/reprocess/`, {});
          await refreshResources();
        } catch (err) {
          if (kbUploadNote) kbUploadNote.textContent = 'Reprocess error: ' + (err.message || err);
        } finally { btn.disabled = false; }
      }
      if (action === 'delete') {
        if (!window.confirm('Delete this resource, all of its extracted/processed files, and mark dependent answers as needing review?')) return;
        btn.disabled = true;
        try {
          await postJSON(`/api/kb/resources/${id}/delete/`, {});
          await refreshResources();
        } catch (err) {
          if (kbUploadNote) kbUploadNote.textContent = 'Delete error: ' + (err.message || err);
        } finally { btn.disabled = false; }
      }
    });

    kbResourcesBody.addEventListener('change', async (e) => {
      const cb = e.target.closest('.kb-active-toggle');
      if (!cb) return;
      const requested = cb.checked;
      cb.disabled = true;
      try {
        await postJSON(`/api/kb/resources/${cb.dataset.id}/update/`, { is_active: requested });
        if (kbUploadNote) kbUploadNote.textContent = requested ? 'Resource activated.' : 'Resource deactivated.';
      } catch (err) {
        cb.checked = !requested;
        if (kbUploadNote) kbUploadNote.textContent = 'Toggle error: ' + (err.message || err);
      } finally {
        cb.disabled = false;
        await refreshResources();
      }
    });

    if (kbEditDialog && kbEditForm) {
      const cancel = document.getElementById('kbEditCancel');
      if (cancel) cancel.addEventListener('click', () => kbEditDialog.close());
      kbEditForm.addEventListener('submit', async (e) => {
        e.preventDefault();
        const id = kbEditDialog.dataset.resourceId;
        const payload = {
          title: document.getElementById('editTitle').value,
          author: document.getElementById('editAuthor').value,
          language: document.getElementById('editLanguage').value,
          subject: document.getElementById('editSubject').value,
          edition: document.getElementById('editEdition').value,
          category: document.getElementById('editCategory').value,
        };
        try {
          await postJSON(`/api/kb/resources/${id}/update/`, payload);
          kbEditDialog.close();
          await refreshResources();
        } catch (err) {
          if (kbUploadNote) kbUploadNote.textContent = 'Edit error: ' + (err.message || err);
        }
      });
    }
  }

  // --- Fast Knowledge / Fast A&Q search ---
  const kbSearchForm = document.getElementById('kbSearchForm');
  const kbSearchInput = document.getElementById('kbSearchInput');
  const kbSearchResults = document.getElementById('kbSearchResults');
  if (kbSearchForm && kbSearchInput && kbSearchResults) {
    kbSearchForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      const query = kbSearchInput.value.trim();
      if (!query) return;
      kbSearchResults.textContent = 'Searching...';
      try {
        const data = await postJSON('/api/kb/search/', { query });
        const results = data.results || [];
        kbSearchResults.innerHTML = '';
        if (!results.length) {
          kbSearchResults.textContent = 'No relevant Knowledge Base passages found (insufficient information).';
          return;
        }
        results.forEach((item) => {
          const box = document.createElement('div');
          box.className = 'kb-result';
          const head = document.createElement('div');
          head.className = 'kb-result-head';
          const loc = [item.chapter, item.heading, item.page_number ? `p.${item.page_number}` : ''].filter(Boolean).join(' · ');
          const title = document.createElement('span');
          title.textContent = `${item.title}${item.author ? ' — ' + item.author : ''}${loc ? ' (' + loc + ')' : ''}`;
          const score = document.createElement('span');
          score.textContent = `score ${item.score}`;
          head.appendChild(title);
          head.appendChild(score);
          const body = document.createElement('div');
          body.className = 'kb-result-body';
          body.textContent = item.text;
          box.appendChild(head);
          box.appendChild(body);
          kbSearchResults.appendChild(box);
        });
      } catch (err) {
        kbSearchResults.textContent = 'Search error: ' + (err.message || err);
      }
    });
  }
})();
