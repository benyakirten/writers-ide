CREATE TABLE bundled_catalog_state (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    catalog_id TEXT NOT NULL CHECK (length(catalog_id) > 0),
    editor_component_id INTEGER NOT NULL UNIQUE
        REFERENCES components(id) ON DELETE RESTRICT,
    menu_component_id INTEGER NOT NULL UNIQUE
        REFERENCES components(id) ON DELETE RESTRICT,
    CHECK (editor_component_id <> menu_component_id)
) STRICT;
