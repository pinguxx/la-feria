/**
 * 🎪 FERIA BRIDGE SDK • Conexión Cross-Game para La Feria
 * 
 * Permite que cualquier juego funcione tanto:
 * 1. STANDALONE: Modo autónomo si el usuario llega directamente.
 * 2. FERIA HUB: Modo conectado si el usuario llega desde La Feria con ?pass=...&hub=...
 * 
 * Inyecta automáticamente el botón «🎪 Volver a la Feria», pre-llena apodo y avatar,
 * y expone `window.FeriaBridge.reportWin({ coins, tickets, score })`.
 */
(function() {
  'use strict';

  // Configuración predeterminada
  const DEFAULT_HUB_URL = 'https://pinguxx.github.io/la-feria/';
  
  // 1. Extraer parámetros de URL
  const urlParams = new URLSearchParams(window.location.search);
  const launchToken = urlParams.get('token') || '';
  const passId = urlParams.get('pass') || '';
  const mesaCode = (urlParams.get('mesa') || '').trim().toUpperCase();
  const roomCode = (urlParams.get('room') || '').trim();
  const lang = (urlParams.get('lang') || 'es').toLowerCase() === 'en' ? 'en' : 'es';
  const playerName = urlParams.get('player') || urlParams.get('name') || urlParams.get('nickname') || urlParams.get('nick') || '';
  const playerAvatar = urlParams.get('avatar') || '🤼';
  const hubUrl = urlParams.get('hub') || DEFAULT_HUB_URL;
  const isFromFeria = Boolean(
    launchToken ||
    mesaCode ||
    urlParams.get('hub') ||
    urlParams.get('pass') ||
    urlParams.get('feria') ||
    urlParams.get('player') ||
    urlParams.get('name') ||
    urlParams.get('nickname')
  );

  // Limpiar credenciales/tokens de la URL para que no queden en historial o capturas
  if ((launchToken || passId) && window.history && typeof window.history.replaceState === 'function') {
    try {
      const cleaned = new URL(window.location.href);
      cleaned.searchParams.delete('token');
      cleaned.searchParams.delete('pass');
      window.history.replaceState({}, document.title, cleaned.pathname + cleaned.search + cleaned.hash);
    } catch (_) {}
  }

  // 2. Helper de escape HTML
  function escapeHtml(str) {
    if (!str) return '';
    return String(str)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
  }

  // 3. Exponer API global
  window.FeriaBridge = {
    launchToken: launchToken,
    passId: passId,
    mesaCode: mesaCode,
    roomCode: roomCode,
    lang: lang,
    playerName: playerName,
    playerAvatar: playerAvatar,
    hubUrl: hubUrl,
    isFromFeria: isFromFeria,

    /**
     * Reporta una victoria o monedas ganadas de vuelta a La Feria
     */
    reportWin: async function(options) {
      if ((!launchToken && !passId) || !hubUrl) return false;
      const opts = options || {};
      const payload = {
        game_id: opts.gameId || window.location.pathname.replace(/^\/|\/$/g, '') || 'juego_satelite',
        coins: opts.coins || 50,
        tickets: opts.tickets || 2,
        score: opts.score || 0,
        note: opts.note || (lang === 'en' ? 'Match victory' : 'Victoria en partida')
      };
      if (launchToken) {
        payload.launch_token = launchToken;
      } else if (passId) {
        payload.passport_id = passId;
      }
      if (mesaCode) {
        payload.mesa_code = mesaCode;
      }

      try {
        const targetUrl = `${hubUrl.replace(/\/$/, '')}/api/rewards/award`;
        const res = await fetch(targetUrl, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(payload)
        });
        return res.ok;
      } catch (err) {
        console.warn('🎪 [FeriaBridge] No se pudo reportar recompensa al hub:', err);
        return false;
      }
    }
  };

  // 4. Inyectar estilos CSS para el botón «Volver a la Feria»
  function injectStyles() {
    if (document.getElementById('feria-bridge-styles')) return;
    const style = document.createElement('style');
    style.id = 'feria-bridge-styles';
    style.textContent = `
      .feria-bridge-btn {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        background: rgba(15, 23, 42, 0.92);
        color: #fef08a;
        text-decoration: none;
        padding: 5px 12px;
        border-radius: 9999px;
        border: 1.5px solid #f59e0b;
        font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
        font-size: 12.5px;
        font-weight: 700;
        box-shadow: 0 2px 10px rgba(0, 0, 0, 0.4), 0 0 10px rgba(245, 158, 11, 0.25);
        backdrop-filter: blur(8px);
        -webkit-backdrop-filter: blur(8px);
        transition: transform 0.2s, background 0.2s, box-shadow 0.2s, border-color 0.2s;
        user-select: none;
        cursor: pointer;
        white-space: nowrap;
        pointer-events: auto;
      }

      .feria-bridge-btn:hover {
        background: rgba(30, 41, 59, 0.98);
        border-color: #fbbf24;
        transform: translateY(-1px);
        box-shadow: 0 4px 16px rgba(0, 0, 0, 0.55), 0 0 14px rgba(251, 191, 36, 0.45);
        color: #ffffff;
      }

      .feria-bridge-btn:active {
        transform: translateY(0);
      }

      .feria-bridge-in-header {
        position: relative;
        z-index: 50;
        margin-right: 6px;
      }

      .feria-bridge-floating {
        position: fixed;
        bottom: 18px;
        left: 18px;
        z-index: 999999;
        box-shadow: 0 4px 18px rgba(0, 0, 0, 0.5), 0 0 14px rgba(245, 158, 11, 0.35);
      }

      .feria-bridge-icon {
        font-size: 15px;
        line-height: 1;
      }

      .feria-bridge-label {
        letter-spacing: 0.3px;
      }

      .feria-bridge-player-pill {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        background: rgba(245, 158, 11, 0.22);
        border: 1px solid rgba(245, 158, 11, 0.45);
        padding: 2px 7px;
        border-radius: 999px;
        font-size: 11px;
        color: #fbbf24;
        margin-left: 2px;
      }

      @media (max-width: 640px) {
        .feria-bridge-btn {
          padding: 4px 9px;
          font-size: 11px;
          gap: 4px;
        }
        .feria-bridge-floating {
          bottom: 12px;
          left: 12px;
        }
        .feria-bridge-icon {
          font-size: 13px;
        }
        .feria-bridge-player-pill {
          display: none;
        }
      }
    `;
    document.head.appendChild(style);
  }

  // 5. Inyectar botón en el DOM
  function injectBridgeUI() {
    let link = document.getElementById('feria-bridge-widget');
    injectStyles();

    if (!link) {
      link = document.createElement('a');
      link.id = 'feria-bridge-widget';
      let targetHref = hubUrl;
      if (mesaCode) {
        try {
          const u = new URL(hubUrl);
          u.searchParams.set('mesa', mesaCode);
          targetHref = u.toString();
        } catch (_) {
          targetHref = `${hubUrl.replace(/\/$/, '')}/?mesa=${encodeURIComponent(mesaCode)}`;
        }
      }
      link.href = targetHref;
      link.setAttribute('rel', 'noopener noreferrer');

      if (mesaCode) {
        const label = lang === 'en' ? `Back to Family Table (${mesaCode})` : `Volver a la Mesa (${mesaCode})`;
        link.title = lang === 'en' ? 'Return to your family table in La Feria' : 'Volver a tu Mesa Familiar en La Feria';
        link.setAttribute('aria-label', label);
        link.innerHTML = `
          <span class="feria-bridge-icon" aria-hidden="true">👨‍👩‍👧‍👦</span>
          <span class="feria-bridge-label">${escapeHtml(label)}</span>
          ${playerName ? `<span class="feria-bridge-player-pill">${escapeHtml(playerAvatar)} ${escapeHtml(playerName)}</span>` : ''}
        `;
      } else if (isFromFeria) {
        const label = lang === 'en' ? 'Back to La Feria' : 'Volver a la Feria';
        link.title = lang === 'en' ? 'Return to the La Feria hub' : 'Volver al portal principal de La Feria';
        link.setAttribute('aria-label', label);
        link.innerHTML = `
          <span class="feria-bridge-icon" aria-hidden="true">🎪</span>
          <span class="feria-bridge-label">${label}</span>
          ${playerName ? `<span class="feria-bridge-player-pill">${escapeHtml(playerAvatar)} ${escapeHtml(playerName)}</span>` : ''}
        `;
      } else {
        link.title = lang === 'en'
          ? 'Explore traditional Mexican games at La Feria'
          : 'Explorar la colección completa de Juegos Tradicionales Mexicanos en La Feria';
        link.setAttribute('aria-label', 'La Feria');
        link.innerHTML = `
          <span class="feria-bridge-icon" aria-hidden="true">🎪</span>
          <span class="feria-bridge-label">La Feria</span>
        `;
      }
    }

    // Buscar si existe barra de acciones en cabecera
    const headerActions = document.querySelector('.header-actions, .header-controls');
    if (headerActions) {
      if (link.parentElement !== headerActions) {
        link.className = 'feria-bridge-btn feria-bridge-in-header';
        headerActions.insertBefore(link, headerActions.firstChild);
      }
    } else {
      if (!link.parentElement) {
        link.className = 'feria-bridge-btn feria-bridge-floating';
        document.body.appendChild(link);
      }
    }
  }

  // 6. Sincronizar almacenamiento local y memoria de juegos
  function syncPlayerStorage() {
    if (!playerName) return;

    const nameKeys = [
      'canicas_name',
      'pirinola_name',
      'rayuela_player_name',
      'rayuela_name',
      'basta_player_name',
      'basta_name',
      'loteria_player_name',
      'loteria_name',
      'conquian_player_name',
      'conquian_name',
      'oca_player_name',
      'oca_name',
      'shoots_player_name',
      'serpientes_player_name',
      'feria_player_name',
      'player_name',
      'playerName',
      'username',
      'nickname'
    ];
    nameKeys.forEach(k => {
      try {
        localStorage.setItem(k, playerName);
        sessionStorage.setItem(k, playerName);
        if (window.safeStorage && window.safeStorage.setItem) {
          window.safeStorage.setItem(k, playerName);
        }
      } catch (_) {}
    });

    // Limpiar o actualizar sesiones compuestas si pertenecían a un usuario anterior
    try {
      const conquianRaw = localStorage.getItem('conquian_session');
      if (conquianRaw) {
        const cs = JSON.parse(conquianRaw);
        if (cs && cs.playerName && cs.playerName !== playerName) {
          localStorage.removeItem('conquian_session');
          const banner = document.getElementById('resume-banner');
          if (banner) banner.style.display = 'none';
        }
      }
    } catch (_) {}

    try {
      const ocaRaw = localStorage.getItem('oca_session');
      if (ocaRaw) {
        const os = JSON.parse(ocaRaw);
        if (os && os.playerName && os.playerName !== playerName) {
          localStorage.removeItem('oca_session');
        }
      }
    } catch (_) {}

    if (playerAvatar) {
      const avatarKeys = [
        'canicas_avatar',
        'pirinola_avatar',
        'rayuela_avatar',
        'basta_avatar',
        'loteria_avatar',
        'conquian_avatar',
        'oca_avatar',
        'shoots_avatar',
        'serpientes_avatar',
        'player_avatar',
        'avatar'
      ];
      avatarKeys.forEach(k => {
        try {
          localStorage.setItem(k, playerAvatar);
          sessionStorage.setItem(k, playerAvatar);
          if (window.safeStorage && window.safeStorage.setItem) {
            window.safeStorage.setItem(k, playerAvatar);
          }
        } catch (_) {}
      });
    }
  }

  // Ejecutar de inmediato para anticipar la lectura inicial del juego en app.js
  if (isFromFeria) {
    syncPlayerStorage();
  }

  // 7. Pre-llenar inputs de nombre de jugador si vienen del pasaporte
  function autofillPlayerInfo() {
    if (!playerName) return;

    syncPlayerStorage();

    const selectors = [
      '#create-name',
      '#join-name',
      '#player-name-input',
      '#input-name',
      '#input-player-name',
      '#playerName',
      '#player-name',
      '#player',
      '#username',
      '#nickname',
      '#name',
      'input[name="playerName"]',
      'input[name="player_name"]',
      'input[name="nickname"]',
      'input[name="name"]',
      'input[name="create-name"]',
      'input[name="join-name"]',
      'input[autocomplete="nickname"]'
    ];

    const filledElements = new Set();

    selectors.forEach(sel => {
      try {
        const matches = document.querySelectorAll(sel);
        matches.forEach(el => {
          if (el && !filledElements.has(el)) {
            filledElements.add(el);
            if (el.value !== playerName) {
              el.value = playerName;
              el.setAttribute('value', playerName);
              el.dispatchEvent(new Event('input', { bubbles: true }));
              el.dispatchEvent(new Event('change', { bubbles: true }));
            }
          }
        });
      } catch (_) {}
    });

    // Escanear inputs de texto adicionales que correspondan al apodo
    try {
      const allTextInputs = document.querySelectorAll('input[type="text"], input:not([type])');
      allTextInputs.forEach(el => {
        if (filledElements.has(el) || el.readOnly || el.disabled) return;
        const id = (el.id || '').toLowerCase();
        const name = (el.name || '').toLowerCase();
        const placeholder = (el.placeholder || '').toLowerCase();
        const isNameField = id.includes('name') || id.includes('player') || id.includes('nick') ||
                            name.includes('name') || name.includes('player') || name.includes('nick') ||
                            placeholder.includes('apodo') || placeholder.includes('nombre') || placeholder.includes('nickname');
        const isBlacklisted = id.includes('room') || id.includes('code') || id.includes('chat') || id.includes('share') || id.includes('search') ||
                              name.includes('room') || name.includes('code') || name.includes('chat') || name.includes('share') || name.includes('search');
        if (isNameField && !isBlacklisted) {
          filledElements.add(el);
          if (el.value !== playerName) {
            el.value = playerName;
            el.setAttribute('value', playerName);
            el.dispatchEvent(new Event('input', { bubbles: true }));
            el.dispatchEvent(new Event('change', { bubbles: true }));
          }
        }
      });
    } catch (_) {}

    // Selección de avatar
    if (playerAvatar) {
      try {
        const pickerItems = document.querySelectorAll(
          '.picker-item, .avatar-option, .avatar-btn, .avatar-choice, .avatar-opt, [data-avatar], #avatar-picker button, #avatar-grid button, #avatar-selector button, .avatar-selector div'
        );
        for (const btn of pickerItems) {
          const dataAv = btn.getAttribute('data-avatar');
          const txt = (btn.textContent || '').trim();
          if (dataAv === playerAvatar || txt === playerAvatar || txt.includes(playerAvatar)) {
            btn.click();
            break;
          }
        }
      } catch (_) {}
    }

    // Auto-llenar código de sala si viene desde una Mesa Familiar
    if (roomCode) {
      const roomSelectors = ['#room-code', '#join-room-code', '#roomCode', 'input[name="room"]', 'input[name="roomCode"]', 'input[name="room_code"]'];
      roomSelectors.forEach(sel => {
        try {
          document.querySelectorAll(sel).forEach(el => {
            if (el && !el.value) {
              el.value = roomCode;
              el.setAttribute('value', roomCode);
              el.dispatchEvent(new Event('input', { bubbles: true }));
              el.dispatchEvent(new Event('change', { bubbles: true }));
            }
          });
        } catch (_) {}
      });
    }
  }

  function initBridge() {
    syncPlayerStorage();
    injectBridgeUI();
    autofillPlayerInfo();

    // Re-checar si componentes de interfaz se cargan dinámicamente
    setTimeout(() => {
      syncPlayerStorage();
      injectBridgeUI();
      autofillPlayerInfo();
    }, 150);

    setTimeout(() => {
      syncPlayerStorage();
      injectBridgeUI();
      autofillPlayerInfo();
    }, 500);

    setTimeout(() => {
      injectBridgeUI();
      autofillPlayerInfo();
    }, 1500);
  }

  // Iniciar cuando el DOM esté listo
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', initBridge);
  } else {
    initBridge();
  }
})();
