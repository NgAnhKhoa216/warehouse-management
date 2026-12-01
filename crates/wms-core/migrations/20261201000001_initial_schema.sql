-- Initial schema for the Warehouse Management System.
-- Conventions:
--   * UUID primary keys for business entities, text codes for roles/permissions.
--   * NUMERIC(18,4) for money, NUMERIC(18,3) for quantities.
--   * TIMESTAMPTZ for instants (stored UTC), DATE for business document dates.
--   * Stock is never edited directly: inventory_balances is only changed by the Rust
--     posting services, and every change is written to the append-only inventory_transactions ledger.


-- ---------------------------------------------------------------- settings / numbering
CREATE TABLE application_settings (
    key         TEXT PRIMARY KEY,
    value       JSONB NOT NULL,
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE document_sequences (
    prefix      TEXT NOT NULL,
    year        INT  NOT NULL,
    last_value  BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (prefix, year)
);

-- ---------------------------------------------------------------- security
CREATE TABLE permissions (
    code        TEXT PRIMARY KEY,
    module      TEXT NOT NULL,
    description TEXT NOT NULL
);

CREATE TABLE roles (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code        TEXT NOT NULL UNIQUE,
    name        TEXT NOT NULL,
    description TEXT,
    is_system   BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE role_permissions (
    role_id         UUID NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    permission_code TEXT NOT NULL REFERENCES permissions(code) ON DELETE CASCADE,
    PRIMARY KEY (role_id, permission_code)
);

CREATE TABLE users (
    id                    UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    username              TEXT NOT NULL,
    full_name             TEXT NOT NULL,
    email                 TEXT,
    password_hash         TEXT NOT NULL,
    is_active             BOOLEAN NOT NULL DEFAULT TRUE,
    must_change_password  BOOLEAN NOT NULL DEFAULT FALSE,
    failed_login_count    INT NOT NULL DEFAULT 0,
    locked_until          TIMESTAMPTZ,
    last_login_at         TIMESTAMPTZ,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_username_lower_uq ON users (lower(username));

CREATE TABLE user_roles (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role_id UUID NOT NULL REFERENCES roles(id) ON DELETE RESTRICT,
    PRIMARY KEY (user_id, role_id)
);

CREATE TABLE login_history (
    id          BIGSERIAL PRIMARY KEY,
    user_id     UUID REFERENCES users(id) ON DELETE SET NULL,
    username    TEXT NOT NULL,
    success     BOOLEAN NOT NULL,
    reason      TEXT,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX login_history_user_idx ON login_history (user_id, occurred_at DESC);

CREATE TABLE audit_logs (
    id          BIGSERIAL PRIMARY KEY,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    user_id     UUID REFERENCES users(id) ON DELETE SET NULL,
    action      TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id   TEXT,
    details     JSONB NOT NULL DEFAULT '{}'::jsonb
);
CREATE INDEX audit_logs_time_idx ON audit_logs (occurred_at DESC);
CREATE INDEX audit_logs_entity_idx ON audit_logs (entity_type, entity_id);

-- ---------------------------------------------------------------- master data
CREATE TABLE product_categories (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code        TEXT NOT NULL UNIQUE,
    name        TEXT NOT NULL,
    parent_id   UUID REFERENCES product_categories(id) ON DELETE RESTRICT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE warehouses (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code        TEXT NOT NULL UNIQUE,
    name        TEXT NOT NULL,
    address     TEXT,
    manager     TEXT,
    phone       TEXT,
    status      TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE','INACTIVE')),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE warehouse_locations (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    warehouse_id  UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    code          TEXT NOT NULL,
    name          TEXT,
    zone          TEXT,
    rack          TEXT,
    shelf         TEXT,
    bin           TEXT,
    capacity      NUMERIC(18,3) CHECK (capacity IS NULL OR capacity >= 0),
    is_default    BOOLEAN NOT NULL DEFAULT FALSE,
    status        TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE','INACTIVE')),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (warehouse_id, code),
    UNIQUE (id, warehouse_id)
);
CREATE UNIQUE INDEX warehouse_locations_one_default ON warehouse_locations (warehouse_id) WHERE is_default;

CREATE TABLE suppliers (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code            TEXT NOT NULL UNIQUE,
    name            TEXT NOT NULL,
    contact_person  TEXT,
    phone           TEXT,
    email           TEXT,
    address         TEXT,
    tax_id          TEXT,
    payment_terms   TEXT,
    notes           TEXT,
    status          TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE','INACTIVE')),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX suppliers_name_idx ON suppliers (lower(name));

CREATE TABLE products (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    sku                 TEXT NOT NULL,
    barcode             TEXT,
    name                TEXT NOT NULL,
    description         TEXT,
    category_id         UUID REFERENCES product_categories(id) ON DELETE RESTRICT,
    uom                 TEXT NOT NULL DEFAULT 'PCS',
    cost_price          NUMERIC(18,4) NOT NULL DEFAULT 0 CHECK (cost_price >= 0),
    selling_price       NUMERIC(18,4) NOT NULL DEFAULT 0 CHECK (selling_price >= 0),
    min_stock           NUMERIC(18,3) NOT NULL DEFAULT 0 CHECK (min_stock >= 0),
    max_stock           NUMERIC(18,3) CHECK (max_stock IS NULL OR max_stock >= 0),
    default_location_id UUID REFERENCES warehouse_locations(id) ON DELETE SET NULL,
    track_lots          BOOLEAN NOT NULL DEFAULT FALSE,
    track_expiry        BOOLEAN NOT NULL DEFAULT FALSE,
    status              TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE','INACTIVE','DISCONTINUED')),
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (max_stock IS NULL OR max_stock >= min_stock)
);
CREATE UNIQUE INDEX products_sku_uq ON products (lower(sku));
CREATE UNIQUE INDEX products_barcode_uq ON products (barcode) WHERE barcode IS NOT NULL;
CREATE INDEX products_name_idx ON products (lower(name));
CREATE INDEX products_category_idx ON products (category_id);

-- ---------------------------------------------------------------- inventory core
-- Every unit of stock belongs to a lot. Products that are not lot-tracked get one lot per
-- receipt line automatically; this gives FIFO allocation and per-lot cost valuation for free.
CREATE TABLE inventory_lots (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    product_id    UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    lot_number    TEXT NOT NULL,
    expiry_date   DATE,
    unit_cost     NUMERIC(18,4) NOT NULL DEFAULT 0 CHECK (unit_cost >= 0),
    received_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    source_type   TEXT NOT NULL,
    source_id     UUID,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (product_id, lot_number)
);
CREATE INDEX inventory_lots_expiry_idx ON inventory_lots (expiry_date) WHERE expiry_date IS NOT NULL;

CREATE TABLE inventory_balances (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    product_id        UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    warehouse_id      UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    location_id       UUID NOT NULL,
    lot_id            UUID NOT NULL REFERENCES inventory_lots(id) ON DELETE RESTRICT,
    quantity          NUMERIC(18,3) NOT NULL DEFAULT 0,
    reserved_quantity NUMERIC(18,3) NOT NULL DEFAULT 0 CHECK (reserved_quantity >= 0),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (location_id, warehouse_id) REFERENCES warehouse_locations(id, warehouse_id) ON DELETE RESTRICT,
    UNIQUE (product_id, location_id, lot_id)
);
CREATE INDEX inventory_balances_product_wh_idx ON inventory_balances (product_id, warehouse_id);
CREATE INDEX inventory_balances_location_idx ON inventory_balances (location_id);

CREATE TABLE inventory_transactions (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    seq             BIGSERIAL UNIQUE,
    occurred_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    txn_date        DATE NOT NULL DEFAULT CURRENT_DATE,
    txn_type        TEXT NOT NULL CHECK (txn_type IN ('RECEIPT','ISSUE','TRANSFER_OUT','TRANSFER_IN','ADJUSTMENT','COUNT')),
    product_id      UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    warehouse_id    UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    location_id     UUID NOT NULL REFERENCES warehouse_locations(id) ON DELETE RESTRICT,
    lot_id          UUID NOT NULL REFERENCES inventory_lots(id) ON DELETE RESTRICT,
    quantity        NUMERIC(18,3) NOT NULL CHECK (quantity <> 0),
    balance_after   NUMERIC(18,3) NOT NULL,
    unit_cost       NUMERIC(18,4) NOT NULL DEFAULT 0,
    reference_type  TEXT NOT NULL,
    reference_id    UUID NOT NULL,
    reference_no    TEXT NOT NULL,
    reason          TEXT,
    user_id         UUID REFERENCES users(id) ON DELETE SET NULL
);
CREATE INDEX inventory_transactions_product_idx ON inventory_transactions (product_id, occurred_at DESC);
CREATE INDEX inventory_transactions_date_idx ON inventory_transactions (txn_date, txn_type);
CREATE INDEX inventory_transactions_ref_idx ON inventory_transactions (reference_type, reference_id);
CREATE INDEX inventory_transactions_wh_idx ON inventory_transactions (warehouse_id, occurred_at DESC);

-- The ledger is append-only.
CREATE FUNCTION inventory_transactions_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'inventory_transactions is append-only (% not allowed)', TG_OP;
END $$;
CREATE TRIGGER inventory_transactions_no_update BEFORE UPDATE OR DELETE ON inventory_transactions
    FOR EACH ROW EXECUTE FUNCTION inventory_transactions_immutable();

-- ---------------------------------------------------------------- purchasing
CREATE TABLE purchase_orders (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    po_no           TEXT NOT NULL UNIQUE,
    supplier_id     UUID NOT NULL REFERENCES suppliers(id) ON DELETE RESTRICT,
    warehouse_id    UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    order_date      DATE NOT NULL,
    expected_date   DATE,
    status          TEXT NOT NULL DEFAULT 'DRAFT'
                    CHECK (status IN ('DRAFT','PENDING','APPROVED','PARTIALLY_RECEIVED','COMPLETED','CANCELLED')),
    notes           TEXT,
    total_amount    NUMERIC(18,4) NOT NULL DEFAULT 0,
    created_by      UUID REFERENCES users(id) ON DELETE SET NULL,
    approved_by     UUID REFERENCES users(id) ON DELETE SET NULL,
    approved_at     TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX purchase_orders_supplier_idx ON purchase_orders (supplier_id, order_date DESC);
CREATE INDEX purchase_orders_status_idx ON purchase_orders (status);

CREATE TABLE purchase_order_items (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    purchase_order_id UUID NOT NULL REFERENCES purchase_orders(id) ON DELETE CASCADE,
    line_no           INT NOT NULL,
    product_id        UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    quantity          NUMERIC(18,3) NOT NULL CHECK (quantity > 0),
    unit_price        NUMERIC(18,4) NOT NULL CHECK (unit_price >= 0),
    received_quantity NUMERIC(18,3) NOT NULL DEFAULT 0 CHECK (received_quantity >= 0),
    notes             TEXT,
    UNIQUE (purchase_order_id, line_no)
);
CREATE INDEX purchase_order_items_product_idx ON purchase_order_items (product_id);

-- ---------------------------------------------------------------- documents
CREATE TABLE goods_receipts (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    receipt_no        TEXT NOT NULL UNIQUE,
    receipt_date      DATE NOT NULL,
    supplier_id       UUID REFERENCES suppliers(id) ON DELETE RESTRICT,
    warehouse_id      UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    purchase_order_id UUID REFERENCES purchase_orders(id) ON DELETE RESTRICT,
    status            TEXT NOT NULL DEFAULT 'DRAFT' CHECK (status IN ('DRAFT','POSTED','CANCELLED')),
    notes             TEXT,
    request_id        UUID UNIQUE,
    created_by        UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_by         UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_at         TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX goods_receipts_date_idx ON goods_receipts (receipt_date DESC);

CREATE TABLE goods_receipt_items (
    id                     UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    goods_receipt_id       UUID NOT NULL REFERENCES goods_receipts(id) ON DELETE CASCADE,
    line_no                INT NOT NULL,
    product_id             UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    location_id            UUID NOT NULL REFERENCES warehouse_locations(id) ON DELETE RESTRICT,
    purchase_order_item_id UUID REFERENCES purchase_order_items(id) ON DELETE RESTRICT,
    expected_quantity      NUMERIC(18,3) CHECK (expected_quantity IS NULL OR expected_quantity >= 0),
    quantity               NUMERIC(18,3) NOT NULL CHECK (quantity > 0),
    unit_cost              NUMERIC(18,4) NOT NULL CHECK (unit_cost >= 0),
    lot_number             TEXT,
    expiry_date            DATE,
    lot_id                 UUID REFERENCES inventory_lots(id) ON DELETE RESTRICT,
    notes                  TEXT,
    UNIQUE (goods_receipt_id, line_no)
);

CREATE TABLE goods_issues (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    issue_no      TEXT NOT NULL UNIQUE,
    issue_date    DATE NOT NULL,
    warehouse_id  UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    recipient     TEXT,
    department    TEXT,
    customer      TEXT,
    reference     TEXT,
    reason        TEXT NOT NULL,
    status        TEXT NOT NULL DEFAULT 'DRAFT' CHECK (status IN ('DRAFT','POSTED','CANCELLED')),
    notes         TEXT,
    request_id    UUID UNIQUE,
    created_by    UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_by     UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_at     TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX goods_issues_date_idx ON goods_issues (issue_date DESC);

CREATE TABLE goods_issue_items (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    goods_issue_id  UUID NOT NULL REFERENCES goods_issues(id) ON DELETE CASCADE,
    line_no         INT NOT NULL,
    product_id      UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    location_id     UUID REFERENCES warehouse_locations(id) ON DELETE RESTRICT,
    lot_id          UUID REFERENCES inventory_lots(id) ON DELETE RESTRICT,
    quantity        NUMERIC(18,3) NOT NULL CHECK (quantity > 0),
    total_cost      NUMERIC(18,4),
    notes           TEXT,
    UNIQUE (goods_issue_id, line_no)
);

CREATE TABLE stock_transfers (
    id                         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    transfer_no                TEXT NOT NULL UNIQUE,
    transfer_date              DATE NOT NULL,
    source_warehouse_id        UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    destination_warehouse_id   UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    status                     TEXT NOT NULL DEFAULT 'DRAFT' CHECK (status IN ('DRAFT','POSTED','CANCELLED')),
    notes                      TEXT,
    request_id                 UUID UNIQUE,
    created_by                 UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_by                  UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_at                  TIMESTAMPTZ,
    created_at                 TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at                 TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE stock_transfer_items (
    id                       UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    stock_transfer_id        UUID NOT NULL REFERENCES stock_transfers(id) ON DELETE CASCADE,
    line_no                  INT NOT NULL,
    product_id               UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    source_location_id       UUID REFERENCES warehouse_locations(id) ON DELETE RESTRICT,
    destination_location_id  UUID NOT NULL REFERENCES warehouse_locations(id) ON DELETE RESTRICT,
    lot_id                   UUID REFERENCES inventory_lots(id) ON DELETE RESTRICT,
    quantity                 NUMERIC(18,3) NOT NULL CHECK (quantity > 0),
    notes                    TEXT,
    UNIQUE (stock_transfer_id, line_no)
);

CREATE TABLE stock_adjustments (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    adjustment_no    TEXT NOT NULL UNIQUE,
    adjustment_date  DATE NOT NULL,
    warehouse_id     UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    reason_code      TEXT NOT NULL CHECK (reason_code IN ('DAMAGED','EXPIRED','LOST','FOUND','CORRECTION','COUNT','OTHER')),
    status           TEXT NOT NULL DEFAULT 'DRAFT' CHECK (status IN ('DRAFT','POSTED','CANCELLED')),
    notes            TEXT,
    inventory_count_id UUID,
    request_id       UUID UNIQUE,
    created_by       UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_by        UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_at        TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE stock_adjustment_items (
    id                   UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    stock_adjustment_id  UUID NOT NULL REFERENCES stock_adjustments(id) ON DELETE CASCADE,
    line_no              INT NOT NULL,
    product_id           UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    location_id          UUID NOT NULL REFERENCES warehouse_locations(id) ON DELETE RESTRICT,
    lot_id               UUID REFERENCES inventory_lots(id) ON DELETE RESTRICT,
    quantity_change      NUMERIC(18,3) NOT NULL CHECK (quantity_change <> 0),
    unit_cost            NUMERIC(18,4) CHECK (unit_cost IS NULL OR unit_cost >= 0),
    notes                TEXT,
    UNIQUE (stock_adjustment_id, line_no)
);

CREATE TABLE inventory_counts (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    count_no       TEXT NOT NULL UNIQUE,
    count_date     DATE NOT NULL,
    warehouse_id   UUID NOT NULL REFERENCES warehouses(id) ON DELETE RESTRICT,
    location_id    UUID REFERENCES warehouse_locations(id) ON DELETE RESTRICT,
    status         TEXT NOT NULL DEFAULT 'IN_PROGRESS' CHECK (status IN ('IN_PROGRESS','POSTED','CANCELLED')),
    notes          TEXT,
    adjustment_id  UUID REFERENCES stock_adjustments(id) ON DELETE SET NULL,
    created_by     UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_by      UUID REFERENCES users(id) ON DELETE SET NULL,
    posted_at      TIMESTAMPTZ,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
ALTER TABLE stock_adjustments ADD CONSTRAINT stock_adjustments_count_fk
    FOREIGN KEY (inventory_count_id) REFERENCES inventory_counts(id) ON DELETE SET NULL;

CREATE TABLE inventory_count_items (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    inventory_count_id  UUID NOT NULL REFERENCES inventory_counts(id) ON DELETE CASCADE,
    product_id          UUID NOT NULL REFERENCES products(id) ON DELETE RESTRICT,
    location_id         UUID NOT NULL REFERENCES warehouse_locations(id) ON DELETE RESTRICT,
    lot_id              UUID REFERENCES inventory_lots(id) ON DELETE RESTRICT, -- NULL = stock found that the system did not know about
    system_quantity     NUMERIC(18,3) NOT NULL DEFAULT 0,
    counted_quantity    NUMERIC(18,3) CHECK (counted_quantity IS NULL OR counted_quantity >= 0),
    unit_cost           NUMERIC(18,4),
    notes               TEXT,
    UNIQUE NULLS NOT DISTINCT (inventory_count_id, product_id, location_id, lot_id)
);

-- ---------------------------------------------------------------- reporting view
CREATE VIEW product_stock_summary AS
SELECT p.id AS product_id,
       COALESCE(SUM(b.quantity), 0)::NUMERIC(18,3)                  AS on_hand,
       COALESCE(SUM(b.reserved_quantity), 0)::NUMERIC(18,3)         AS reserved,
       COALESCE(SUM(b.quantity * l.unit_cost), 0)::NUMERIC(18,4)    AS stock_value
FROM products p
LEFT JOIN inventory_balances b ON b.product_id = p.id
LEFT JOIN inventory_lots l ON l.id = b.lot_id
GROUP BY p.id;

-- ---------------------------------------------------------------- seed: permissions & roles
INSERT INTO permissions (code, module, description) VALUES
 ('dashboard.view',        'dashboard',  'View dashboard'),
 ('products.view',         'products',   'View products'),
 ('products.manage',       'products',   'Create / edit / import products and categories'),
 ('products.delete',       'products',   'Delete products'),
 ('warehouses.view',       'warehouses', 'View warehouses and locations'),
 ('warehouses.manage',     'warehouses', 'Create / edit warehouses and locations'),
 ('suppliers.view',        'suppliers',  'View suppliers'),
 ('suppliers.manage',      'suppliers',  'Create / edit / delete suppliers'),
 ('inventory.view',        'inventory',  'View stock balances and movements'),
 ('inventory.negative',    'inventory',  'Allow issuing below zero stock'),
 ('receipts.create',       'receipts',   'Create / edit goods receipts'),
 ('receipts.post',         'receipts',   'Confirm (post) goods receipts'),
 ('issues.create',         'issues',     'Create / edit goods issues'),
 ('issues.post',           'issues',     'Confirm (post) goods issues'),
 ('transfers.create',      'transfers',  'Create / edit stock transfers'),
 ('transfers.post',        'transfers',  'Confirm (post) stock transfers'),
 ('adjustments.create',    'adjustments','Create / edit stock adjustments'),
 ('adjustments.post',      'adjustments','Post stock adjustments'),
 ('counts.manage',         'counts',     'Create and record inventory counts'),
 ('counts.post',           'counts',     'Post inventory count variances'),
 ('po.view',               'purchasing', 'View purchase orders'),
 ('po.manage',             'purchasing', 'Create / edit purchase orders'),
 ('po.approve',            'purchasing', 'Approve / cancel purchase orders'),
 ('reports.view',          'reports',    'View and export reports'),
 ('users.manage',          'users',      'Manage users, roles and permissions'),
 ('audit.view',            'users',      'View audit and login history'),
 ('backup.manage',         'system',     'Backup and restore the database'),
 ('settings.manage',       'system',     'Change application settings');

INSERT INTO roles (code, name, description, is_system) VALUES
 ('ADMIN',      'Administrator',        'Full access',                                   TRUE),
 ('MANAGER',    'Warehouse Manager',    'Runs warehouse operations and approves documents', TRUE),
 ('STAFF',      'Warehouse Staff',      'Prepares receipts, issues and transfers',      TRUE),
 ('CONTROLLER', 'Inventory Controller', 'Stock counts, adjustments and reports',        TRUE),
 ('VIEWER',     'Viewer',               'Read-only access',                             TRUE);

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r CROSS JOIN permissions p WHERE r.code = 'ADMIN';

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r JOIN permissions p ON p.code IN (
  'dashboard.view','products.view','products.manage','products.delete','warehouses.view','warehouses.manage',
  'suppliers.view','suppliers.manage','inventory.view','receipts.create','receipts.post','issues.create','issues.post',
  'transfers.create','transfers.post','adjustments.create','adjustments.post','counts.manage','counts.post',
  'po.view','po.manage','po.approve','reports.view','audit.view','backup.manage')
WHERE r.code = 'MANAGER';

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r JOIN permissions p ON p.code IN (
  'dashboard.view','products.view','warehouses.view','suppliers.view','inventory.view',
  'receipts.create','issues.create','transfers.create','counts.manage','po.view')
WHERE r.code = 'STAFF';

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r JOIN permissions p ON p.code IN (
  'dashboard.view','products.view','warehouses.view','suppliers.view','inventory.view',
  'adjustments.create','adjustments.post','counts.manage','counts.post','po.view','reports.view','audit.view')
WHERE r.code = 'CONTROLLER';

INSERT INTO role_permissions (role_id, permission_code)
SELECT r.id, p.code FROM roles r JOIN permissions p ON p.code IN (
  'dashboard.view','products.view','warehouses.view','suppliers.view','inventory.view','po.view','reports.view')
WHERE r.code = 'VIEWER';

INSERT INTO application_settings (key, value) VALUES
 ('company',          '{"name": "My Company", "address": "", "phone": "", "tax_id": ""}'),
 ('inventory',        '{"allow_negative_stock": false, "low_stock_uses_min": true}'),
 ('backup',           '{"auto_enabled": false, "interval_hours": 24, "directory": null, "keep_last": 14, "last_backup_at": null}'),
 ('security',         '{"max_failed_logins": 5, "lockout_minutes": 15}');
