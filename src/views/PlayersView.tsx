import { useEffect, useRef, useState, type FormEvent } from "react";
import * as api from "../lib/tauri";
import { formatSessionDuration } from "../lib/format";
import { useBeebStore } from "../store/useBeebStore";
import type { PlayerAction, PlayersSnapshot, ServerEntry } from "../types/beeb";
import { ConfirmDialog, CARD, INPUT_CLASS, PRIMARY_BUTTON, SECONDARY_BUTTON, tabClass } from "../components/ui";
import { Hexagon } from "../components/Hexagon";

type Tab = "online" | "whitelist" | "operators" | "banned";

interface PlayerRow {
  key: string;
  name: string;
  online: boolean;
  role: string;
  detail: string;
  isOp: boolean;
}

const PLAYER_NAME = /^[A-Za-z0-9_]{1,16}$/;

const AVATAR_STYLES = [
  ["text-secondary-container", "text-on-secondary-container"],
  ["text-primary-container", "text-on-primary-container"],
  ["text-tertiary-container", "text-on-tertiary-container"],
];

function initials(name: string): string {
  const cleaned = name.replace(/[^A-Za-z0-9]/g, "");
  return (cleaned.slice(0, 2) || "?").toUpperCase();
}

function avatarStyle(name: string): (typeof AVATAR_STYLES)[number] {
  let hash = 0;
  for (const char of name) {
    hash = (hash + char.charCodeAt(0)) % AVATAR_STYLES.length;
  }
  return AVATAR_STYLES[hash];
}

function roleClass(role: string): string {
  switch (role) {
    case "Operator":
      return "bg-primary-container text-on-primary-container";
    case "Member":
      return "bg-secondary-container text-on-secondary-container";
    case "Banned":
      return "bg-error-container text-on-error-container";
    default:
      return "bg-surface-variant text-primary";
  }
}

function shortUuid(uuid: string): string {
  return uuid.length > 13 ? `${uuid.slice(0, 8)}…` : uuid;
}

export function PlayersView({ server }: { server: ServerEntry }) {
  const status = useBeebStore((state) => state.statuses[server.id] ?? "stopped");
  const telemetry = useBeebStore((state) => state.telemetry[server.id]);
  const playerKey = telemetry?.player_names.join("\u0000") ?? "";

  const [tab, setTab] = useState<Tab>("online");
  const [snapshot, setSnapshot] = useState<PlayersSnapshot | null>(null);
  const [fetchedAt, setFetchedAt] = useState(() => Date.now());
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [retry, setRetry] = useState(0);
  const [search, setSearch] = useState("");
  const [pending, setPending] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [addOpen, setAddOpen] = useState(false);
  const [addName, setAddName] = useState("");
  const [confirm, setConfirm] = useState<{ action: PlayerAction; playerName: string; title: string; message: string; confirmLabel: string } | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const requestSeq = useRef(0);

  const mutationsDisabled = pending !== null || status === "starting" || status === "stopping";

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    const seq = ++requestSeq.current;
    let cancelled = false;
    setLoading(true);
    api
      .listPlayers(server.id)
      .then((next) => {
        if (!cancelled && seq === requestSeq.current) {
          setSnapshot(next);
          setFetchedAt(Date.now());
          setNow(Date.now());
          setLoadError(null);
        }
      })
      .catch((error) => {
        if (!cancelled && seq === requestSeq.current) {
          setLoadError(api.beebErrorMessage(error));
        }
      })
      .finally(() => {
        if (!cancelled && seq === requestSeq.current) {
          setLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [playerKey, retry, server.id, status]);

  async function runAction(action: PlayerAction, playerName: string): Promise<boolean> {
    if (pending) {
      return false;
    }
    const key = `${action}:${playerName}`;
    setPending(key);
    setActionError(null);
    try {
      const next = await api.playerAction(server.id, action, playerName);
      requestSeq.current += 1;
      setSnapshot(next);
      setFetchedAt(Date.now());
      setNow(Date.now());
      setLoadError(null);
      return true;
    } catch (error) {
      setActionError(api.beebErrorMessage(error));
      return false;
    } finally {
      setPending(null);
    }
  }

  async function handleAdd(event: FormEvent) {
    event.preventDefault();
    const value = addName.trim();
    if (!PLAYER_NAME.test(value)) {
      setActionError("Player names must be 1-16 characters using letters, digits, or underscores.");
      return;
    }
    const ok = await runAction("whitelist_add", value);
    if (ok) {
      setAddOpen(false);
      setAddName("");
      setTab("whitelist");
    }
  }

  function requestConfirmation(action: PlayerAction, playerName: string) {
    if (action === "ban") {
      setConfirm({
        action,
        playerName,
        title: "Ban player",
        message: `Ban ${playerName}? They will be disconnected and blocked from rejoining until pardoned.`,
        confirmLabel: "Ban Player",
      });
    } else if (action === "whitelist_remove") {
      setConfirm({
        action,
        playerName,
        title: "Remove from whitelist",
        message: `Remove ${playerName} from the whitelist? They will not be able to join while the whitelist is enforced.`,
        confirmLabel: "Remove Player",
      });
    } else {
      void runAction(action, playerName);
    }
  }

  const online = snapshot?.online ?? [];
  const whitelist = snapshot?.whitelist ?? [];
  const operators = snapshot?.operators ?? [];
  const banned = snapshot?.banned ?? [];

  const rows: PlayerRow[] =
    tab === "online"
      ? online.map((player) => ({
          key: `online:${player.name.toLowerCase()}`,
          name: player.name,
          online: true,
          role: player.is_op ? "Operator" : "Member",
          detail:
            player.session_seconds === null
              ? "Session --"
              : `Session ${formatSessionDuration(player.session_seconds + Math.max(0, Math.floor((now - fetchedAt) / 1000)))}`,
          isOp: player.is_op,
        }))
      : tab === "whitelist"
        ? whitelist.map((player) => ({
            key: `whitelist:${player.uuid || player.name.toLowerCase()}`,
            name: player.name,
            online: online.some((entry) => entry.name.toLowerCase() === player.name.toLowerCase()),
            role: "Whitelisted",
            detail: player.uuid ? `UUID ${shortUuid(player.uuid)}` : "Whitelisted player",
            isOp: false,
          }))
        : tab === "operators"
          ? operators.map((player) => ({
              key: `operator:${player.uuid || player.name.toLowerCase()}`,
              name: player.name,
              online: online.some((entry) => entry.name.toLowerCase() === player.name.toLowerCase()),
              role: "Operator",
              detail: `Level ${player.level}${player.bypasses_player_limit ? " · Bypasses player limit" : ""}`,
              isOp: true,
            }))
          : banned.map((player) => ({
              key: `banned:${player.uuid || player.name.toLowerCase()}`,
              name: player.name,
              online: false,
              role: "Banned",
              detail: player.reason || "No reason recorded",
              isOp: false,
            }));

  const query = search.trim().toLowerCase();
  const visibleRows = query ? rows.filter((row) => row.name.toLowerCase().includes(query)) : rows;

  const tabs: Array<{ id: Tab; label: string; count: number }> = [
    { id: "online", label: "Online", count: online.length },
    { id: "whitelist", label: "Whitelist", count: whitelist.length },
    { id: "operators", label: "Operators", count: operators.length },
    { id: "banned", label: "Banned", count: banned.length },
  ];

  function emptyText(): string {
    if (query) {
      return `No players match “${search.trim()}” in ${tab}.`;
    }
    switch (tab) {
      case "online":
        return status === "online" ? "No players online." : "The server is offline. Start it to see online players.";
      case "whitelist":
        return "No players on the whitelist yet.";
      case "operators":
        return "No operators configured.";
      case "banned":
        return "No banned players.";
    }
  }

  function actionButton(
    action: PlayerAction,
    playerName: string,
    label: string,
    busyLabel: string,
    disabled = false,
  ) {
    const key = `${action}:${playerName}`;
    const isPending = pending === key;
    return (
      <button
        key={action}
        type="button"
        onClick={() => requestConfirmation(action, playerName)}
        disabled={mutationsDisabled || disabled}
        className="rounded border border-outline-variant bg-surface-container-lowest px-gutter-md py-gutter-xs font-body text-label-md text-on-surface transition-colors duration-[var(--motion-state)] ease-state hover:bg-surface-container disabled:pointer-events-none disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
      >
        {isPending ? busyLabel : label}
      </button>
    );
  }

  return (
    <section className="flex flex-col gap-gutter-md">
      <div className="flex flex-wrap items-center justify-between gap-gutter-md">
        <h2 className="font-display text-title-lg text-on-surface">Players</h2>
        <div className="flex flex-wrap items-center gap-gutter-sm">
          <button
            type="button"
            onClick={() => {
              setAddOpen((open) => !open);
              setActionError(null);
            }}
            aria-expanded={addOpen}
            className={SECONDARY_BUTTON}
          >
            <span className="material-symbols-outlined text-body-lg" aria-hidden="true">
              person_add
            </span>
            <span>Add Player</span>
          </button>
          <div className="relative">
            <span
              className="pointer-events-none absolute left-gutter-sm top-1/2 -translate-y-1/2 material-symbols-outlined text-body-lg text-on-surface-variant"
              aria-hidden="true"
            >
              search
            </span>
            <input
              type="search"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder="Filter players..."
              aria-label="Filter players"
              className={`${INPUT_CLASS} w-56 pl-8`}
            />
          </div>
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-gutter-sm">
        <div role="group" aria-label="Player lists" className="inline-flex flex-wrap items-center gap-gutter-xs rounded-full border border-outline-variant bg-surface-container-lowest p-gutter-xs">
          {tabs.map((item) => (
            <button
              key={item.id}
              type="button"
              aria-pressed={tab === item.id}
              onClick={() => setTab(item.id)}
              className={tabClass(tab === item.id)}
            >
              {item.label} ({item.count})
            </button>
          ))}
        </div>
        {loading && snapshot && (
          <span role="status" className="font-body text-label-sm text-on-surface-variant">
            Refreshing players…
          </span>
        )}
      </div>

      {addOpen && (
        <form onSubmit={(event) => void handleAdd(event)} className={`${CARD} flex flex-wrap items-end gap-gutter-sm p-gutter-md`}>
          <label className="flex min-w-52 flex-1 flex-col gap-gutter-xs">
            <span className="font-body text-label-md text-on-surface">Player name to whitelist</span>
            <input
              type="text"
              value={addName}
              onChange={(event) => setAddName(event.target.value)}
              placeholder="e.g. BeeKeeper_99"
              autoComplete="off"
              spellCheck={false}
              disabled={mutationsDisabled}
              className={INPUT_CLASS}
            />
          </label>
          <button type="submit" disabled={mutationsDisabled || addName.trim() === ""} className={PRIMARY_BUTTON}>
            {pending === `whitelist_add:${addName.trim()}` ? "Adding…" : "Add to Whitelist"}
          </button>
          <button
            type="button"
            onClick={() => {
              setAddOpen(false);
              setAddName("");
            }}
            disabled={pending !== null}
            className={SECONDARY_BUTTON}
          >
            Cancel
          </button>
          <p className="w-full font-body text-body-md text-on-surface-variant">
            Adding while the server is stopped requires the player to already be known to this server (from a previous join, whitelist, OP list, or ban list).
          </p>
        </form>
      )}

      {(actionError || loadError) && (
        <div role="alert" className="flex flex-wrap items-center justify-between gap-gutter-sm rounded border border-error/30 bg-error-container px-gutter-md py-gutter-sm font-body text-body-md text-on-error-container">
          <span>{actionError ?? loadError}</span>
          {loadError && !actionError && (
            <button
              type="button"
              onClick={() => setRetry((value) => value + 1)}
              className="rounded border border-error/30 px-gutter-sm py-gutter-xs font-body text-label-md hover:bg-error/10"
            >
              Retry
            </button>
          )}
        </div>
      )}

      <div className={`${CARD} overflow-x-auto`}>
        <table className="w-full min-w-[640px] border-collapse text-left">
          <thead>
            <tr className="border-b border-outline-variant font-body text-label-sm uppercase tracking-wider text-on-surface-variant">
              <th scope="col" className="px-gutter-lg py-gutter-md">Player</th>
              <th scope="col" className="px-gutter-lg py-gutter-md">Role</th>
              <th scope="col" className="px-gutter-lg py-gutter-md">Session / Details</th>
              <th scope="col" className="px-gutter-lg py-gutter-md text-right">Actions</th>
            </tr>
          </thead>
          <tbody>
            {!snapshot && loading ? (
              <tr>
                <td colSpan={4} className="px-gutter-lg py-section text-center font-body text-body-md text-on-surface-variant">
                  Loading players…
                </td>
              </tr>
            ) : !snapshot && loadError ? (
              <tr>
                <td colSpan={4} className="px-gutter-lg py-section text-center font-body text-body-md text-on-surface-variant">
                  Players could not be loaded. Use Retry above.
                </td>
              </tr>
            ) : visibleRows.length === 0 ? (
              <tr>
                <td colSpan={4} className="px-gutter-lg py-section text-center font-body text-body-md text-on-surface-variant">
                  {emptyText()}
                </td>
              </tr>
            ) : (
              visibleRows.map((row) => {
                const [fillClass, iconClass] = avatarStyle(row.name);
                const hasActions =
                  (tab === "online" && row.online) ||
                  tab === "whitelist" ||
                  tab === "operators" ||
                  tab === "banned";
                return (
                  <tr key={row.key} className="border-b border-outline-variant last:border-b-0">
                    <td className="px-gutter-lg py-gutter-md">
                      <div className="flex items-center gap-gutter-md">
                        <div className="relative flex h-9 w-9 shrink-0 items-center justify-center" aria-hidden="true">
                          <Hexagon className={`absolute inset-0 h-9 w-9 ${fillClass}`} />
                          <span className={`relative font-body text-label-sm ${iconClass}`}>{initials(row.name)}</span>
                        </div>
                        <div className="flex min-w-0 flex-col">
                          <span className="flex items-center gap-gutter-xs font-body text-label-lg text-on-surface">
                            <span className="truncate">{row.name}</span>
                            {row.online && <span className="h-2 w-2 shrink-0 rounded-full bg-secondary" title="Online" />}
                          </span>
                        </div>
                      </div>
                    </td>
                    <td className="px-gutter-lg py-gutter-md">
                      <span className={`inline-flex items-center rounded-full px-gutter-sm py-gutter-xs font-body text-label-sm ${roleClass(row.role)}`}>
                        {row.role}
                      </span>
                    </td>
                    <td className="px-gutter-lg py-gutter-md font-mono text-mono-sm text-on-surface-variant">
                      {row.detail}
                    </td>
                    <td className="px-gutter-lg py-gutter-md">
                      <div className="flex flex-wrap items-center justify-end gap-gutter-xs">
                        {hasActions && tab === "online" && (
                          <>
                            {!row.isOp
                              ? actionButton("op", row.name, "OP", "Opping…")
                              : actionButton("deop", row.name, "De-OP", "Removing…")}
                            {actionButton("kick", row.name, "Kick", "Kicking…")}
                            {actionButton("ban", row.name, "Ban", "Banning…")}
                          </>
                        )}
                        {hasActions && tab === "whitelist" &&
                          actionButton("whitelist_remove", row.name, "Remove", "Removing…")}
                        {hasActions && tab === "operators" &&
                          actionButton("deop", row.name, "De-OP", "Removing…")}
                        {hasActions && tab === "banned" &&
                          actionButton("pardon", row.name, "Pardon", "Pardoning…")}
                      </div>
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {confirm && (
        <ConfirmDialog
          title={confirm.title}
          message={confirm.message}
          confirmLabel={confirm.confirmLabel}
          busy={pending !== null}
          onConfirm={() => {
            const current = confirm;
            setConfirm(null);
            void runAction(current.action, current.playerName);
          }}
          onClose={() => setConfirm(null)}
        />
      )}
    </section>
  );
}
