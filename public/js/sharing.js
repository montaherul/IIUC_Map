(function () {
  var AUDIENCES = [
    { value: 'selected', label: 'Selected people' },
    { value: 'students', label: 'Students & teachers' },
    { value: 'teachers', label: 'Teachers only' },
  ];
  var DEFAULT_AUDIENCE = 'selected';

  function audienceLabel(value) {
    switch (value) {
      case 'selected':
        return 'Selected people';
      case 'students':
      case 'all_authenticated':
      case 'campus':
        return 'Students & teachers';
      case 'teachers':
        return 'Teachers only';
      case 'none':
      case '':
      case null:
      case undefined:
        return 'Nobody';
      default:
        return String(value);
    }
  }

  function formatTime(expiresAt, humanTime) {
    var fn = null;
    if (typeof humanTime === 'function') fn = humanTime;
    else if (window.IIUC && typeof window.IIUC.humanTime === 'function') fn = window.IIUC.humanTime;
    if (fn) {
      var text = fn(expiresAt);
      if (text) return text;
    }
    var date = new Date(expiresAt);
    if (Number.isNaN(date.getTime())) return '';
    try {
      return date.toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' });
    } catch (_) {
      return '';
    }
  }

  // prefs is the object returned by GET /location/status as data.prefs:
  // { is_sharing, audience, expires_at, selectedUserIds, paused }.
  // The backend derives paused as (!is_sharing && audience !== 'none'),
  // so treat either signal as paused when not sharing.
  function stateInfo(prefs, humanTime) {
    var p = prefs || null;
    var sharing = !!(p && p.is_sharing);
    var paused = !sharing && !!(p && (p.paused || (p.audience && p.audience !== 'none')));

    if (sharing) {
      var label = audienceLabel(p.audience);
      var until = p.expires_at ? formatTime(p.expires_at, humanTime) : '';
      return {
        state: 'sharing',
        badgeClass: 'badge ok',
        badgeText: 'Sharing on',
        sentence: until ? label + ' can see you until ' + until : label + ' can see you',
      };
    }
    if (paused) {
      return {
        state: 'paused',
        badgeClass: 'badge warn',
        badgeText: 'Paused',
        sentence: 'Paused — nobody can see you right now',
      };
    }
    return {
      state: 'off',
      badgeClass: 'badge warn',
      badgeText: 'Sharing off',
      sentence: 'Only you can see your location',
    };
  }

  function resolveEl(el) {
    if (!el) return null;
    if (typeof el === 'string') {
      try { return document.getElementById(el); } catch (_) { return null; }
    }
    return el;
  }

  function setDisabled(el, disabled) {
    var node = resolveEl(el);
    if (node) node.disabled = !!disabled;
  }

  function applyButtonStates(buttons, state) {
    var b = buttons || {};
    var s = null;
    if (typeof state === 'string') s = state;
    else if (state && typeof state === 'object') s = state.state;
    if (s === 'on') s = 'sharing';
    if (s !== 'sharing' && s !== 'paused') s = 'off';

    setDisabled(b.start, s !== 'off');
    setDisabled(b.pause, s !== 'sharing');
    setDisabled(b.resume, s !== 'paused');
    setDisabled(b.stop, !(s === 'sharing' || s === 'paused'));
  }

  // Searchable multi-select for sharing recipients (Select2-style UX,
  // vanilla). Wraps the existing native <select multiple>: the select stays
  // in the DOM (hidden) as the value source, so existing code reading
  // select.selectedOptions keeps working unchanged.
  function createRecipientPicker(selectEl) {
    if (!selectEl || selectEl._picker) return (selectEl && selectEl._picker) || null;
    var wrap = document.createElement('div');
    wrap.className = 'recipient-picker';
    var chips = document.createElement('div');
    chips.className = 'recipient-chips';
    chips.hidden = true;
    var input = document.createElement('input');
    input.type = 'search';
    input.className = 'recipient-search';
    input.placeholder = 'Search people by name…';
    input.setAttribute('aria-label', 'Search people by name');
    var list = document.createElement('div');
    list.className = 'recipient-list';
    list.hidden = true;
    list.setAttribute('role', 'listbox');
    selectEl.hidden = true;
    wrap.appendChild(chips);
    wrap.appendChild(input);
    wrap.appendChild(list);
    if (selectEl.parentNode) selectEl.parentNode.insertBefore(wrap, selectEl);
    wrap.appendChild(selectEl);

    function dispatchChange() {
      try { selectEl.dispatchEvent(new Event('change', { bubbles: true })); } catch (_) {}
    }
    function renderList() {
      var q = input.value.trim().toLowerCase();
      var opts = Array.prototype.filter.call(selectEl.options, function (o) {
        return o.value && (!q || o.textContent.toLowerCase().indexOf(q) >= 0);
      });
      list.innerHTML = '';
      if (!opts.length) {
        var empty = document.createElement('div');
        empty.className = 'recipient-empty muted';
        empty.textContent = q ? 'No people match your search.' : 'No other approved users yet.';
        list.appendChild(empty);
        return;
      }
      opts.forEach(function (o) {
        var b = document.createElement('button');
        b.type = 'button';
        b.className = 'recipient-option';
        b.setAttribute('role', 'option');
        b.setAttribute('aria-selected', String(o.selected));
        b.dataset.value = o.value;
        b.textContent = o.textContent + (o.selected ? ' ✓' : '');
        b.addEventListener('mousedown', function (e) { e.preventDefault(); });
        b.addEventListener('click', function () {
          o.selected = !o.selected;
          dispatchChange();
          sync();
        });
        list.appendChild(b);
      });
    }
    function sync() {
      chips.innerHTML = '';
      var sel = Array.prototype.filter.call(selectEl.options, function (o) { return o.value && o.selected; });
      chips.hidden = !sel.length;
      sel.forEach(function (o) {
        var chip = document.createElement('span');
        chip.className = 'recipient-chip';
        var label = document.createElement('span');
        label.textContent = o.textContent;
        chip.appendChild(label);
        var x = document.createElement('button');
        x.type = 'button';
        x.className = 'recipient-chip-remove';
        x.textContent = '×';
        x.setAttribute('aria-label', 'Remove ' + o.textContent);
        x.addEventListener('click', function () {
          o.selected = false;
          dispatchChange();
          sync();
        });
        chip.appendChild(x);
        chips.appendChild(chip);
      });
      renderList();
    }
    input.addEventListener('focus', function () { renderList(); list.hidden = false; });
    input.addEventListener('input', function () { renderList(); list.hidden = false; });
    input.addEventListener('blur', function () { setTimeout(function () { list.hidden = true; }, 120); });
    var picker = { refresh: sync, input: input, list: list };
    selectEl._picker = picker;
    sync();
    return picker;
  }

  window.IIUCSharing = {
    AUDIENCES: AUDIENCES,
    DEFAULT_AUDIENCE: DEFAULT_AUDIENCE,
    audienceLabel: audienceLabel,
    stateInfo: stateInfo,
    applyButtonStates: applyButtonStates,
    createRecipientPicker: createRecipientPicker,
  };
})();
