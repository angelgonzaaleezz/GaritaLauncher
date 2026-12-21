import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, LoaderCircle, Search } from "lucide-react";

type Option = { value: string; label: string };
type Props = {
  label: string;
  value: string;
  options: Option[];
  onChange: (value: string) => void;
  placeholder: string;
  empty: string;
  searchLabel: string;
  searchable?: boolean;
  loading?: boolean;
  disabled?: boolean;
  compact?: boolean;
};

export function Select({
  label,
  value,
  options,
  onChange,
  placeholder,
  empty,
  searchLabel,
  searchable = options.length > 8,
  loading = false,
  disabled = false,
  compact = false,
}: Props) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const popup = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const [position, setPosition] = useState<CSSProperties>({});
  const selected = options.find((option) => option.value === value);
  const filtered = query.trim()
    ? options.filter((option) =>
        (option.label + " " + option.value)
          .toLowerCase()
          .includes(query.trim().toLowerCase()),
      )
    : options;
  const activeIndex = Math.min(active, Math.max(0, filtered.length - 1));
  const activeId = filtered.length ? `${id}-option-${activeIndex}` : undefined;

  const close = (restoreFocus = false) => {
    setOpen(false);
    if (restoreFocus) trigger.current?.focus();
  };
  const show = (last = false) => {
    if (disabled || loading) return;
    setQuery("");
    const current = options.findIndex((option) => option.value === value);
    setActive(
      current >= 0 ? current : last ? Math.max(0, options.length - 1) : 0,
    );
    setOpen(true);
  };
  const choose = (option: Option) => {
    close(true);
    onChange(option.value);
  };

  useLayoutEffect(() => {
    if (!open) return;
    const update = () => {
      const rect = trigger.current?.getBoundingClientRect();
      if (!rect) return;
      const below = window.innerHeight - rect.bottom - 12;
      const above = rect.top - 12;
      const upward = below < 240 && above > below;
      const width = Math.min(
        window.innerWidth - 16,
        Math.max(rect.width, compact ? 260 : rect.width),
      );
      setPosition({
        left: Math.max(8, Math.min(rect.left, window.innerWidth - width - 8)),
        width,
        maxHeight: Math.max(100, Math.min(320, upward ? above : below)),
        ...(upward
          ? { bottom: window.innerHeight - rect.top + 6 }
          : { top: rect.bottom + 6 }),
        transformOrigin: upward ? "bottom" : "top",
      });
    };
    update();
    window.addEventListener("resize", update);
    window.addEventListener("scroll", update, true);
    return () => {
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", update, true);
    };
  }, [open, compact]);

  useEffect(() => {
    if (!open) return;
    if (searchable) search.current?.focus();
    const outside = (event: PointerEvent) => {
      const target = event.target as Node;
      if (
        !trigger.current?.contains(target) &&
        !popup.current?.contains(target)
      ) {
        close();
      }
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open, searchable]);

  useEffect(() => {
    if (open && (disabled || loading)) close();
  }, [open, disabled, loading]);

  useEffect(() => {
    if (!open) return;
    list.current
      ?.querySelector("[data-active='true']")
      ?.scrollIntoView({ block: "nearest" });
  }, [open, activeIndex, query]);

  const keyboard = (event: KeyboardEvent) => {
    if (!open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) {
        event.preventDefault();
        show(event.key === "ArrowUp");
      }
      return;
    }
    const move = (offset: number) => {
      setActive(
        Math.max(0, Math.min(filtered.length - 1, activeIndex + offset)),
      );
    };
    switch (event.key) {
      case "ArrowDown":
        event.preventDefault();
        move(1);
        break;
      case "ArrowUp":
        event.preventDefault();
        move(-1);
        break;
      case "PageDown":
        event.preventDefault();
        move(7);
        break;
      case "PageUp":
        event.preventDefault();
        move(-7);
        break;
      case "Home":
      case "End":
        if (event.target !== search.current || event.ctrlKey) {
          event.preventDefault();
          setActive(
            event.key === "Home" ? 0 : Math.max(0, filtered.length - 1),
          );
        }
        break;
      case " ":
        if (event.target === search.current) break;
        // Space selects the highlighted item in select-only mode.
        event.preventDefault();
        if (filtered[activeIndex]) choose(filtered[activeIndex]);
        break;
      case "Enter":
        event.preventDefault();
        if (filtered[activeIndex]) choose(filtered[activeIndex]);
        break;
      case "Escape":
        event.preventDefault();
        event.stopPropagation();
        close(true);
        break;
      case "Tab":
        close(true);
        break;
      default:
        if (
          !searchable &&
          event.key.length === 1 &&
          !event.ctrlKey &&
          !event.metaKey
        ) {
          const index = filtered.findIndex((option) =>
            option.label.toLowerCase().startsWith(event.key.toLowerCase()),
          );
          if (index >= 0) setActive(index);
        }
    }
  };

  return (
    <div className={`custom-select ${compact ? "compact-select" : ""}`}>
      <button
        ref={trigger}
        type="button"
        role="combobox"
        aria-label={label}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={open ? `${id}-list` : undefined}
        aria-activedescendant={open && !searchable ? activeId : undefined}
        className={"select-trigger " + (open ? "select-open" : "")}
        onClick={() => (open ? close(true) : show())}
        onKeyDown={keyboard}
        disabled={disabled || loading}
        title={selected?.label}
      >
        <span className={selected ? "" : "select-placeholder"}>
          {selected?.label || placeholder}
        </span>
        {loading ? (
          <LoaderCircle className="spin" size={16} aria-hidden />
        ) : (
          <ChevronDown className="select-chevron" size={16} aria-hidden />
        )}
      </button>
      {open &&
        createPortal(
          <div className="select-popup" ref={popup} style={position}>
            {searchable && (
              <div className="select-search">
                <Search size={16} aria-hidden />
                <input
                  ref={search}
                  role="combobox"
                  aria-expanded="true"
                  aria-autocomplete="list"
                  aria-controls={`${id}-list`}
                  aria-activedescendant={activeId}
                  aria-label={searchLabel}
                  placeholder={searchLabel}
                  value={query}
                  onChange={(event) => {
                    setQuery(event.target.value);
                    setActive(0);
                  }}
                  onKeyDown={keyboard}
                />
              </div>
            )}
            <div
              className="select-options"
              id={`${id}-list`}
              role="listbox"
              aria-label={label}
              ref={list}
            >
              {filtered.map((option, index) => (
                <button
                  id={`${id}-option-${index}`}
                  key={option.value}
                  type="button"
                  role="option"
                  aria-selected={option.value === value}
                  tabIndex={-1}
                  data-active={index === activeIndex}
                  className="select-option"
                  onPointerMove={() => setActive(index)}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => choose(option)}
                >
                  <span>{option.label}</span>
                  {option.value === value && <Check size={16} aria-hidden />}
                </button>
              ))}
              {filtered.length === 0 && (
                <div className="select-empty" role="status">
                  {empty}
                </div>
              )}
            </div>
          </div>,
          document.querySelector(".app") || document.body,
        )}
    </div>
  );
}
