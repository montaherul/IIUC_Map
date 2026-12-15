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

  window.IIUCSharing = {
    AUDIENCES: AUDIENCES,
    DEFAULT_AUDIENCE: DEFAULT_AUDIENCE,
    audienceLabel: audienceLabel,
    stateInfo: stateInfo,
    applyButtonStates: applyButtonStates,
  };
})();
