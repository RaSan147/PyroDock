class Colors:
    TEXT_PRIMARY = "#f1f3f7"
    TEXT_SECONDARY = "#9aa3b2"
    TEXT_MUTED = "#5e6778"

    SUCCESS = "#34d399"
    WARNING = "#fbbf24"
    DANGER = "#f87171"
    ACCENT = "#60a5fa"

    STATUS = {
        "success": SUCCESS,
        "warning": WARNING,
        "danger": DANGER,
        "accent": ACCENT,
        "muted": TEXT_MUTED,
    }


STYLESHEET = f"""
* {{
    color: {Colors.TEXT_PRIMARY};
    font-family: "Segoe UI Variable", "Segoe UI", system-ui, -apple-system, sans-serif;
}}
QWidget#Root {{
    background: rgba(14, 16, 22, 0.76);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 14px;
}}
QFrame#Tile {{
    background-color: rgba(255, 255, 255, 0.035);
    border: 1px solid rgba(255, 255, 255, 0.06);
    border-radius: 10px;
}}
QFrame#Tile:hover {{
    background-color: rgba(255, 255, 255, 0.055);
    border: 1px solid rgba(255, 255, 255, 0.10);
}}
QPushButton {{
    background-color: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 7px;
    padding: 3px 8px;
    color: {Colors.TEXT_PRIMARY};
}}
QPushButton:hover {{
    background-color: rgba(255, 255, 255, 0.12);
    border: 1px solid rgba(255, 255, 255, 0.16);
}}
QPushButton:pressed {{
    background-color: rgba(255, 255, 255, 0.18);
}}
QPushButton#ActionButton {{
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 7px;
    color: {Colors.TEXT_SECONDARY};
}}
QPushButton#ActionButton:hover {{
    background: rgba(255, 255, 255, 0.12);
    border: 1px solid rgba(255, 255, 255, 0.16);
    color: {Colors.TEXT_PRIMARY};
}}
QPushButton#ActionButton:pressed {{
    background: rgba(255, 255, 255, 0.18);
}}
QPushButton#Pill {{
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 12px;
    padding: 2px 8px 2px 7px;
    color: {Colors.TEXT_PRIMARY};
    font-size: 10px;
    font-weight: 500;
    text-align: left;
}}
QPushButton#Pill:hover {{
    background: rgba(255, 255, 255, 0.10);
    border: 1px solid rgba(255, 255, 255, 0.14);
}}
QScrollBar:vertical {{
    width: 5px;
    margin: 5px 2px 5px 0;
    background: transparent;
}}
QScrollBar::handle:vertical {{
    min-height: 28px;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.18);
}}
QScrollBar::handle:vertical:hover {{
    background: rgba(255, 255, 255, 0.34);
}}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{
    height: 0;
    border: none;
}}
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {{
    background: transparent;
}}
QLabel#TileTitle {{
    font-size: 12px;
    font-weight: 600;
    color: {Colors.TEXT_PRIMARY};
}}
QLabel#TileSubtitle {{
    font-size: 10.5px;
    color: {Colors.TEXT_SECONDARY};
}}
QMenu {{
    background: rgba(18, 21, 28, 0.96);
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 10px;
    padding: 4px;
}}
QMenu::item {{
    padding: 5px 12px;
    border-radius: 6px;
    font-size: 11px;
    color: {Colors.TEXT_PRIMARY};
}}
QMenu::item:selected {{
    background: rgba(255, 255, 255, 0.10);
}}
QMenu::separator {{
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 4px 8px;
}}
QDialog {{
    background: #12151c;
    border: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 12px;
}}
QLineEdit {{
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 7px;
    padding: 5px 8px;
    color: {Colors.TEXT_PRIMARY};
    font-size: 11.5px;
    selection-background-color: rgba(96, 165, 250, 0.35);
}}
QLineEdit:focus {{
    border: 1px solid {Colors.ACCENT};
    background: rgba(255, 255, 255, 0.07);
}}
QComboBox {{
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 6px;
    padding: 2px 6px;
    font-size: 10.5px;
    min-height: 20px;
}}
QComboBox::drop-down {{
    border: none;
    width: 18px;
}}
QComboBox QAbstractItemView {{
    background: #14171f;
    border: 1px solid rgba(255, 255, 255, 0.12);
    selection-background-color: rgba(255, 255, 255, 0.12);
}}
"""
