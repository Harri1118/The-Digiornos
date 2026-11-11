import { useEffect, useMemo, useState, type SubmitEvent } from "react";
import { Maximize2, Minus, Plus, Trash2, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import { compareNames } from "@/lib/names";
import { profilePicture } from "@/data/pictures";
import { initialsOf } from "@/components/playerAvatar";
import { adminApi, MAX_QUOTES, pictureError, toLines, type AdminProfile, type ProfileFields } from "./api";

type ProfileWindowProps = {
  token: string;
  profile: AdminProfile | null; // null: a new character
  all: AdminProfile[];          // every character (the relationships picker)
  slot: number;                 // where it opens (windows cascade)
  z: number;                    // stacking order
  onFront: () => void;
  onSaved: (profile: AdminProfile) => void;
  onClose: () => void;
};

type Row = { key: number; other: string; attitude: string };
let nextKey = 0;
const rowsOf = (p: AdminProfile | null): Row[] =>
  (p?.relationships ?? []).map((r) => ({ key: nextKey++, other: r.other_profile_id, attitude: r.attitude }));

// Create or edit one character: a floating, draggable window (the project's convention for things used
// alongside the page), several can be open. Saves the fields, then the relationships, then the picture,
// and shows the server's error text when one is refused.
export default function ProfileWindow({ token, profile, all, slot, z, onFront, onSaved, onClose }: ProfileWindowProps) {
  const drag = useDraggable<HTMLDivElement>();
  const [minimized, setMinimized] = useState(false);
  const [id, setId] = useState(profile?.id ?? "");
  const [created, setCreated] = useState(!!profile); // the id is fixed once the character exists
  const [fields, setFields] = useState({
    display_name: profile?.display_name ?? "",
    persona: profile?.persona ?? "",
    voice: profile?.voice ?? "",
    playstyle: profile?.playstyle ?? "",
    sample_lines: (profile?.sample_lines ?? []).join("\n"),
    reference_quotes: (profile?.reference_quotes ?? []).join("\n"),
  });
  const [rows, setRows] = useState<Row[]>(() => rowsOf(profile));
  const [file, setFile] = useState<File | null>(null);
  const [preview, setPreview] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [confirmRetire, setConfirmRetire] = useState(false);

  const current = all.find((p) => p.id === id) ?? profile;
  const quotes = toLines(fields.reference_quotes).length;
  const title = created ? current?.display_name || id : "New character";
  const others = useMemo(
    () => all.filter((p) => p.id !== id).sort((a, b) => compareNames(a.display_name, b.display_name)),
    [all, id],
  );

  // The chosen file's preview (revoked when replaced or closed).
  useEffect(() => {
    if (!file) return setPreview(null);
    const url = URL.createObjectURL(file);
    setPreview(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);

  const set = (field: keyof typeof fields) => (e: { target: { value: string } }) => {
    setFields((f) => ({ ...f, [field]: e.target.value }));
    setSaved(null);
  };

  const pickFile = (picked: File | undefined) => {
    setSaved(null);
    if (!picked) return setFile(null);
    const problem = pictureError(picked);
    setError(problem);
    setFile(problem ? null : picked);
  };

  const save = async (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    setSaved(null);
    const body: ProfileFields = {
      display_name: fields.display_name,
      persona: fields.persona,
      voice: fields.voice,
      playstyle: fields.playstyle,
      sample_lines: toLines(fields.sample_lines),
      reference_quotes: toLines(fields.reference_quotes),
    };
    const steps = async (): Promise<string | null> => {
      const r = created ? await adminApi.edit(token, id, body) : await adminApi.create(token, { id: id.trim(), ...body });
      if (!r.ok) return r.error;
      setId(r.data.id);
      setCreated(true);
      onSaved(r.data);
      const rel = await adminApi.relationships(
        token,
        r.data.id,
        rows.map((row) => ({ other_profile_id: row.other, attitude: row.attitude })),
      );
      if (!rel.ok) return `Saved, but not the relationships: ${rel.error}`;
      onSaved(rel.data);
      if (file) {
        const pic = await adminApi.uploadPicture(token, r.data.id, file);
        if (!pic.ok) return `Saved, but not the picture: ${pic.error}`;
        setFile(null);
        onSaved(pic.data);
      }
      return null;
    };
    const problem = await steps();
    setBusy(false);
    if (problem) setError(problem);
    else setSaved("Saved.");
  };

  const setRetired = async (retired: boolean) => {
    setBusy(true);
    setError(null);
    const r = retired ? await adminApi.retire(token, id) : await adminApi.restore(token, id);
    setBusy(false);
    setConfirmRetire(false);
    if (!r.ok) return setError(r.error);
    onSaved(r.data);
    setSaved(retired ? "Retired." : "Restored.");
  };

  const picture = preview ?? profilePicture(created ? id : null, current?.avatar);
  return (
    <div
      className="invite admin-window"
      ref={drag.ref}
      style={{ ...drag.style, zIndex: z, top: 64 + slot * 28, left: `calc(50% - 280px + ${slot * 28}px)` }}
      role="dialog"
      aria-label={title}
      onPointerDownCapture={onFront}
    >
      <div className="invite-header" onPointerDown={drag.onPointerDown}>
        <h2 className="invite-title">
          {title}
          {current?.retired && <span className="admin-retired-badge">Retired</span>}
        </h2>
        <span className="window-controls">
          <button
            type="button"
            className="icon-btn"
            onClick={() => setMinimized((m) => !m)}
            aria-label={minimized ? `Restore ${title}` : `Minimize ${title}`}
            title={minimized ? "Restore" : "Minimize"}
          >
            {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
          </button>
          <button type="button" className="icon-btn" onClick={onClose} aria-label={`Close ${title}`} title="Close">
            <X size={16} aria-hidden="true" />
          </button>
        </span>
      </div>

      {!minimized && (
        <form className="invite-body admin-form" onSubmit={save} noValidate>
          <div className="admin-picture-row">
            <span className="admin-picture admin-picture-lg" aria-hidden="true">
              {picture ? <img src={picture} alt="" /> : initialsOf(fields.display_name || id || "?")}
            </span>
            <div className="menu-field">
              <label className="menu-label" htmlFor={`pic-${slot}`}>Picture</label>
              <input
                id={`pic-${slot}`}
                type="file"
                accept="image/jpeg,image/png,image/webp"
                onChange={(e) => pickFile(e.target.files?.[0])}
              />
              <span className="menu-hint">Square images look best (shown in a circle). JPG, PNG or WebP, up to 2 MB.</span>
            </div>
          </div>

          <div className="menu-field">
            <label className="menu-label" htmlFor={`id-${slot}`}>Id</label>
            <input
              id={`id-${slot}`}
              className="menu-input"
              value={id}
              onChange={(e) => setId(e.target.value)}
              readOnly={created}
              placeholder="e.g. tony-soprano"
              autoComplete="off"
            />
            <span className="menu-hint">{created ? "Agents and records use the id: it can't change." : "Kebab-case, lowercase. Can't be changed later."}</span>
          </div>
          <div className="menu-field">
            <label className="menu-label" htmlFor={`name-${slot}`}>Display name</label>
            <input id={`name-${slot}`} className="menu-input" value={fields.display_name} onChange={set("display_name")} autoComplete="off" />
          </div>
          {(["persona", "voice", "playstyle"] as const).map((field) => (
            <div className="menu-field" key={field}>
              <label className="menu-label" htmlFor={`${field}-${slot}`}>{field[0]!.toUpperCase() + field.slice(1)}</label>
              <textarea id={`${field}-${slot}`} className="menu-input admin-textarea" rows={3} value={fields[field]} onChange={set(field)} />
            </div>
          ))}
          <div className="menu-field">
            <label className="menu-label" htmlFor={`lines-${slot}`}>Sample lines</label>
            <textarea id={`lines-${slot}`} className="menu-input admin-textarea" rows={4} value={fields.sample_lines} onChange={set("sample_lines")} />
            <span className="menu-hint">One per line: original lines in the character's voice.</span>
          </div>
          <div className="menu-field">
            <label className="menu-label" htmlFor={`quotes-${slot}`}>Reference quotes</label>
            <textarea id={`quotes-${slot}`} className="menu-input admin-textarea" rows={4} value={fields.reference_quotes} onChange={set("reference_quotes")} />
            <span className={`menu-hint ${quotes > MAX_QUOTES ? "is-error" : ""}`}>
              One per line, {quotes}/{MAX_QUOTES}: real lines agents learn the cadence from.
            </span>
          </div>

          <fieldset className="menu-fieldset">
            <legend className="menu-label">Relationships</legend>
            <span className="menu-hint">How this character feels about others (written for the agent playing it).</span>
            {rows.map((row) => (
              <div className="admin-relationship" key={row.key}>
                <select
                  className="menu-input"
                  aria-label="Other character"
                  value={row.other}
                  onChange={(e) => setRows((rs) => rs.map((r) => (r.key === row.key ? { ...r, other: e.target.value } : r)))}
                >
                  <option value="">Pick a character…</option>
                  {others.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.display_name}
                      {p.retired ? " (retired)" : ""}
                    </option>
                  ))}
                </select>
                <input
                  className="menu-input"
                  aria-label="Attitude"
                  placeholder="e.g. Distrusts him; owes him money."
                  value={row.attitude}
                  onChange={(e) => setRows((rs) => rs.map((r) => (r.key === row.key ? { ...r, attitude: e.target.value } : r)))}
                />
                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => setRows((rs) => rs.filter((r) => r.key !== row.key))}
                  aria-label="Remove relationship"
                  title="Remove"
                >
                  <Trash2 size={15} aria-hidden="true" />
                </button>
              </div>
            ))}
            <button type="button" className="invite-btn admin-add" onClick={() => setRows((rs) => [...rs, { key: nextKey++, other: "", attitude: "" }])}>
              <Plus size={14} aria-hidden="true" /> Add relationship
            </button>
          </fieldset>

          {error && <p className="invite-hint is-warning" role="alert">{error}</p>}
          {confirmRetire && (
            <p className="invite-hint is-warning" role="alert">
              Retire {title}? Its agent accounts are locked out: they can't log in or join or create games, and no new agent can pick it. A game one is already playing finishes normally, and records stay. Restore lets them back in.
            </p>
          )}

          <div className="invite-actions admin-actions">
            {created &&
              (current?.retired ? (
                <button type="button" className="invite-btn" disabled={busy} onClick={() => void setRetired(false)}>
                  Restore
                </button>
              ) : confirmRetire ? (
                <>
                  <button type="button" className="invite-btn" onClick={() => setConfirmRetire(false)}>
                    Keep
                  </button>
                  <button type="button" className="invite-btn admin-btn-danger" disabled={busy} onClick={() => void setRetired(true)}>
                    Retire
                  </button>
                </>
              ) : (
                <button type="button" className="invite-btn admin-btn-danger" onClick={() => setConfirmRetire(true)}>
                  Retire…
                </button>
              ))}
            <span className="admin-spacer" />
            {saved && <span className="menu-saved" role="status">{saved}</span>}
            <button type="submit" className="invite-btn invite-btn-primary" disabled={busy}>
              {busy ? "Saving…" : created ? "Save" : "Create"}
            </button>
          </div>
        </form>
      )}
    </div>
  );
}
