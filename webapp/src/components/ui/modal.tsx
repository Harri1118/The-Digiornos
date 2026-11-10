import React, { useEffect, type ReactNode } from 'react';
import { createPortal } from 'react-dom';


interface ModalProps {
  isOpen: boolean;
  onClose: () => void;
  children: ReactNode;
  // Extra class on the dialog box, e.g. "modal-content-fullscreen" to cover the whole screen.
  className?: string;
}

export default function Modal({ isOpen, onClose, children, className }: ModalProps) {
  // Close on Escape while open.
  useEffect(() => {
    if (!isOpen) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  // Portal to <body> so the modal escapes the sidebar (overflow: hidden) and sits above the map.
  return createPortal(
    <div className="modal-backdrop" onClick={onClose}>
      <div className={`modal-content ${className ?? ""}`} role="dialog" aria-modal="true" onClick={(e: React.MouseEvent) => e.stopPropagation()}>
        <button type="button" className="modal-close-btn" onClick={onClose} aria-label="Close modal">
          &times;
        </button>
        {children}
      </div>
    </div>,
    document.body
  );
}
