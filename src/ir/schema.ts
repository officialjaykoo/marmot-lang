import { z } from "zod";

export const SCHEMA_VERSION = "0.1" as const;

export const NODE_ID_REGEX = /^[a-z][a-z0-9_]{1,48}$/;
export const ENV_KEY_REGEX = /^[A-Z][A-Z0-9_]{0,63}$/;
export const ERROR_CODE_REGEX = /^[A-Z][A-Z0-9_]{1,63}$/;
export const COLUMN_NAME_REGEX = /^[a-z][a-z0-9_]{0,63}$/;
export const DECIMAL_LITERAL_REGEX = /^-?\d+(\.\d+)?$/;

export const NodeIdSchema = z.string().regex(NODE_ID_REGEX, {
  message: "ID must match ^[a-z][a-z0-9_]{1,48}$",
});

/** A fn or type name: a plain id, or `folder/.../id` for a document in a namespace folder (M15). */
export const QualifiedNameSchema = z
  .string()
  .regex(/^(?:[a-z][a-z0-9_]{0,48}\/)*[a-z][a-z0-9_]{1,48}$/, {
    message: "Name must be an ID or folder/ID: ^(?:[a-z][a-z0-9_]{0,48}/)*[a-z][a-z0-9_]{1,48}$",
  });

export const EnvRefSchema = z
  .object({
    $env: z.string().regex(ENV_KEY_REGEX, {
      message: "Environment variable name must match ^[A-Z][A-Z0-9_]{0,63}$",
    }),
  })
  .strict();

export type EnvRef = z.infer<typeof EnvRefSchema>;

export const DecimalLiteralSchema = z.string().regex(DECIMAL_LITERAL_REGEX, {
  message: "Decimal boundary literal must be a numeric string",
});

export const StringTypeSchema = z
  .object({
    type: z.literal("string"),
    min: z.number().int().nonnegative().optional(),
    max: z.number().int().positive().optional(),
    pattern: z.string().min(1).optional(),
    nullable: z.boolean().optional(),
    default: z.string().optional(),
    pk: z.boolean().optional(),
    unique: z.boolean().optional(),
  })
  .strict();

export const IntTypeSchema = z
  .object({
    type: z.literal("int"),
    min: z.number().int().optional(),
    max: z.number().int().optional(),
    nullable: z.boolean().optional(),
    default: z.number().int().optional(),
    pk: z.boolean().optional(),
    unique: z.boolean().optional(),
  })
  .strict();

export const BigIntTypeSchema = z
  .object({
    type: z.literal("bigint"),
    nullable: z.boolean().optional(),
    default: z
      .string()
      .regex(/^-?\d+$/)
      .optional(),
    pk: z.boolean().optional(),
    unique: z.boolean().optional(),
  })
  .strict();

export const DecimalTypeSchema = z
  .object({
    type: z.literal("decimal"),
    precision: z.number().int().min(1).max(38).optional(),
    scale: z.number().int().min(0).max(18).optional(),
    gt: DecimalLiteralSchema.optional(),
    gte: DecimalLiteralSchema.optional(),
    lt: DecimalLiteralSchema.optional(),
    lte: DecimalLiteralSchema.optional(),
    nullable: z.boolean().optional(),
    default: DecimalLiteralSchema.optional(),
  })
  .strict();

export const BooleanTypeSchema = z
  .object({
    type: z.literal("boolean"),
    nullable: z.boolean().optional(),
    default: z.boolean().optional(),
  })
  .strict();

export const UuidTypeSchema = z
  .object({
    type: z.literal("uuid"),
    nullable: z.boolean().optional(),
    pk: z.boolean().optional(),
    unique: z.boolean().optional(),
    default: z.string().min(1).optional(),
  })
  .strict();

export const TimestampTypeSchema = z
  .object({
    type: z.literal("timestamp"),
    nullable: z.boolean().optional(),
    default: z.string().min(1).optional(),
  })
  .strict();

export const EnumTypeSchema = z
  .object({
    type: z.literal("enum"),
    values: z.array(z.string().min(1)).min(1),
    nullable: z.boolean().optional(),
    default: z.string().min(1).optional(),
  })
  .strict();

/** A named type from a `kind: "type"` document (M13). Validated at runtime by its Zod schema. */
export const NamedTypeRefSchema = z
  .object({
    type: z.literal("ref"),
    name: z.string().regex(/^(?:[a-z][a-z0-9_]{0,48}\/)*[a-z][a-z0-9_]{1,48}$/),
    nullable: z.boolean().optional(),
  })
  .strict();

/** Any JSON value, before validation (M13). Inspect it with `json.kind` / `json.get` / `json.has`. */
export const JsonAnyTypeSchema = z
  .object({
    type: z.literal("json_any"),
    nullable: z.boolean().optional(),
  })
  .strict();

export const PrimitiveTypeRefSchema = z.union([
  StringTypeSchema,
  IntTypeSchema,
  BigIntTypeSchema,
  DecimalTypeSchema,
  BooleanTypeSchema,
  UuidTypeSchema,
  TimestampTypeSchema,
  EnumTypeSchema,
  NamedTypeRefSchema,
  JsonAnyTypeSchema,
]);

export const LeafObjectSchema = z.record(z.string().min(1), PrimitiveTypeRefSchema);

export const LeafJsonTypeSchema = z
  .object({
    type: z.literal("json"),
    schema: LeafObjectSchema.optional(),
    nullable: z.boolean().optional(),
  })
  .strict();

export const Level1TypeRefSchema = z.union([PrimitiveTypeRefSchema, LeafJsonTypeSchema]);

export const Level1ArrayTypeSchema = z
  .object({
    type: z.literal("array"),
    items: Level1TypeRefSchema,
    min: z.number().int().nonnegative().optional(),
    max: z.number().int().positive().optional(),
    nullable: z.boolean().optional(),
  })
  .strict();

export const Level2TypeRefSchema = z.union([
  PrimitiveTypeRefSchema,
  LeafJsonTypeSchema,
  Level1ArrayTypeSchema,
]);

/** A string-keyed dictionary (M14): a plain JSON object, read and built with `map.*`. */
export const MapTypeSchema = z
  .object({
    type: z.literal("map"),
    values: Level2TypeRefSchema,
    nullable: z.boolean().optional(),
  })
  .strict();

export const ObjectSchema = z.record(
  z.string().min(1),
  z.union([PrimitiveTypeRefSchema, LeafJsonTypeSchema, Level1ArrayTypeSchema, MapTypeSchema]),
);

export const JsonTypeSchema = z
  .object({
    type: z.literal("json"),
    schema: ObjectSchema.optional(),
    nullable: z.boolean().optional(),
  })
  .strict();

export const ArrayTypeSchema = z
  .object({
    type: z.literal("array"),
    items: Level2TypeRefSchema,
    min: z.number().int().nonnegative().optional(),
    max: z.number().int().positive().optional(),
    nullable: z.boolean().optional(),
  })
  .strict();

export const TypeRefSchema = z.union([
  PrimitiveTypeRefSchema,
  JsonTypeSchema,
  ArrayTypeSchema,
  MapTypeSchema,
]);

export type TypeRef = z.infer<typeof TypeRefSchema>;
export type ObjectTypeMap = z.infer<typeof ObjectSchema>;

export const EnvVarDeclSchema = z
  .object({
    name: z.string().regex(ENV_KEY_REGEX),
    type: z.enum(["string", "int", "boolean"]),
    required: z.boolean().optional(),
    default: z.union([z.string(), z.number().int(), z.boolean()]).optional(),
  })
  .strict();

export const CapabilitySchema = z
  .object({
    id: NodeIdSchema,
    type: z.enum(["postgres", "sqlite", "http", "queue", "fs"]),
    url: EnvRefSchema,
    timeout_ms: z.number().int().positive().optional(),
    api_key: EnvRefSchema.optional(),
    secret: EnvRefSchema.optional(),
    headers: z.record(z.string().min(1), z.union([EnvRefSchema, z.string()])).optional(),
  })
  .strict();

export const DomainErrorSchema = z
  .object({
    code: z.string().regex(ERROR_CODE_REGEX),
    http_status: z.number().int().min(400).max(599),
    message: z.string().min(1),
  })
  .strict();

export const TableIndexSchema = z
  .object({
    name: z.string().min(1),
    columns: z.array(z.string().regex(COLUMN_NAME_REGEX)).min(1),
    unique: z.boolean().optional(),
  })
  .strict();

export const TableSchema = z
  .object({
    id: NodeIdSchema,
    columns: z.record(z.string().regex(COLUMN_NAME_REGEX), TypeRefSchema),
    indexes: z.array(TableIndexSchema).optional(),
  })
  .strict();

export const ModelSchema = z
  .object({
    schema_version: z.literal(SCHEMA_VERSION),
    kind: z.literal("model"),
    id: NodeIdSchema.optional(),
    domain: NodeIdSchema,
    uses: z.array(z.string().min(1)).optional(),
    env: z.array(EnvVarDeclSchema).optional(),
    capabilities: z.array(CapabilitySchema).optional(),
    errors: z.array(DomainErrorSchema).optional(),
    tables: z.array(TableSchema).optional(),
  })
  .strict();

export type ModelDocument = z.infer<typeof ModelSchema>;

export const ExprStringSchema = z.string().min(1);

export const GuardStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("guard"),
    when: ExprStringSchema.optional(),
    condition: ExprStringSchema,
    error: z.string().regex(ERROR_CODE_REGEX),
  })
  .strict();

export const DbGetStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("db_get"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    table: NodeIdSchema,
    where: z.record(z.string().regex(COLUMN_NAME_REGEX), ExprStringSchema),
    lock: z.literal("for_update").optional(),
    not_found_error: z.string().regex(ERROR_CODE_REGEX).optional(),
  })
  .strict();

export const FilterOperatorSchema = z
  .object({
    eq: ExprStringSchema.optional(),
    neq: ExprStringSchema.optional(),
    gt: ExprStringSchema.optional(),
    gte: ExprStringSchema.optional(),
    lt: ExprStringSchema.optional(),
    lte: ExprStringSchema.optional(),
    is_null: z.boolean().optional(),
    is_null_unless: ExprStringSchema.optional(),
  })
  .strict();

export type FilterOperator = z.infer<typeof FilterOperatorSchema>;

export const DbQueryStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("db_query"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    table: NodeIdSchema,
    where: z
      .record(
        z.string().regex(COLUMN_NAME_REGEX),
        z.union([ExprStringSchema, FilterOperatorSchema]),
      )
      .optional(),
    order_by: z
      .object({
        column: z.string().regex(COLUMN_NAME_REGEX),
        direction: z.enum(["asc", "desc"]),
      })
      .strict()
      .optional(),
    limit: z.union([z.number().int().positive(), ExprStringSchema]).optional(),
    cursor: z
      .object({
        column: z.string().regex(COLUMN_NAME_REGEX),
        value: ExprStringSchema,
      })
      .strict()
      .optional(),
  })
  .strict();

export const DbInsertStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("db_insert"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    table: NodeIdSchema,
    values: z.record(z.string().regex(COLUMN_NAME_REGEX), ExprStringSchema),
    on_conflict: z.enum(["error", "do_nothing"]).optional(),
  })
  .strict();

export const DbUpdateStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("db_update"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    table: NodeIdSchema,
    where: z.record(z.string().regex(COLUMN_NAME_REGEX), ExprStringSchema),
    set: z.record(z.string().regex(COLUMN_NAME_REGEX), ExprStringSchema),
    conflict_error: z.string().regex(ERROR_CODE_REGEX).optional(),
  })
  .strict();

export const RetryPolicySchema = z
  .object({
    max_attempts: z.number().int().min(1).max(20),
    backoff: z.literal("exponential"),
    base_ms: z.number().int().positive(),
    retry_on_5xx_only: z.boolean().optional(),
  })
  .strict();

export const HttpCallStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("http_call"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    method: z.enum(["GET", "POST", "PUT", "PATCH", "DELETE"]),
    path: z.string().min(1),
    timeout_ms: z.number().int().positive(),
    retry: RetryPolicySchema.optional(),
    headers: z.record(z.string().min(1), z.union([EnvRefSchema, ExprStringSchema])).optional(),
    query: z.record(z.string().min(1), ExprStringSchema).optional(),
    body: z.record(z.string().min(1), ExprStringSchema).optional(),
    response_schema: ObjectSchema,
    fallback: z
      .record(z.string().min(1), z.union([z.string(), z.number(), z.boolean(), z.null()]))
      .optional(),
  })
  .strict();

export const CustomCallReturnTypeSchema = z.union([
  z.enum(["string", "int", "bigint", "decimal", "boolean", "uuid", "timestamp", "json"]),
  TypeRefSchema,
]);

export const CustomCallStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("custom_call"),
    when: ExprStringSchema.optional(),
    module: NodeIdSchema,
    fn: z.string().regex(/^[a-zA-Z_][a-zA-Z0-9_]{0,63}$/),
    args: z.record(z.string().min(1), ExprStringSchema),
    returns: CustomCallReturnTypeSchema,
  })
  .strict();

export const DbDeleteStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("db_delete"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    table: NodeIdSchema,
    where: z.record(z.string().regex(COLUMN_NAME_REGEX), ExprStringSchema),
    not_found_error: z.string().regex(ERROR_CODE_REGEX).optional(),
  })
  .strict();

export const LocalVarNameSchema = z.string().regex(/^[a-z][a-z0-9_]{0,24}$/);

export const LetStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("let"),
    when: ExprStringSchema.optional(),
    type: TypeRefSchema.optional(),
    value: ExprStringSchema,
  })
  .strict();

export const MapStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("map"),
    when: ExprStringSchema.optional(),
    items: ExprStringSchema,
    item_var: LocalVarNameSchema.optional(),
    filter: ExprStringSchema.optional(),
    /** Body as one expression. Exactly one of `expr` and `fn` (M12). */
    expr: ExprStringSchema.optional(),
    /** Body as a reference to a separate `fn` document, called once per item (M12). */
    fn: QualifiedNameSchema.optional(),
    args: z.record(z.string().min(1), ExprStringSchema).optional(),
    returns: TypeRefSchema.optional(),
  })
  .strict();

export const ReduceStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("reduce"),
    when: ExprStringSchema.optional(),
    items: ExprStringSchema,
    initial: ExprStringSchema,
    acc_var: LocalVarNameSchema.optional(),
    item_var: LocalVarNameSchema.optional(),
    /** Body as one expression. Exactly one of `expr` and `fn` (M12). */
    expr: ExprStringSchema.optional(),
    /** Body as a reference to a separate `fn` document whose output is the next accumulator (M12). */
    fn: QualifiedNameSchema.optional(),
    args: z.record(z.string().min(1), ExprStringSchema).optional(),
    /** Checked after each item on the new accumulator; when true the remaining items are skipped (M12). */
    stop_when: ExprStringSchema.optional(),
    returns: TypeRefSchema,
  })
  .strict();

export const SelectCaseSchema = z
  .object({
    condition: ExprStringSchema,
    value: ExprStringSchema,
  })
  .strict();

/** Picks the value of the first case whose condition is true, else `default` (M12). */
export const SelectStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("select"),
    when: ExprStringSchema.optional(),
    cases: z.array(SelectCaseSchema).min(1),
    default: ExprStringSchema,
  })
  .strict();

export const CallStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("call"),
    when: ExprStringSchema.optional(),
    fn: QualifiedNameSchema,
    args: z.record(z.string().min(1), ExprStringSchema),
  })
  .strict();

export const FsReadStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("fs_read"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    path: ExprStringSchema,
    encoding: z.enum(["utf8", "base64"]).optional(),
    not_found_error: z.string().regex(ERROR_CODE_REGEX).optional(),
  })
  .strict();

export const FsWriteStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("fs_write"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    path: ExprStringSchema,
    content: ExprStringSchema,
    encoding: z.enum(["utf8", "base64"]).optional(),
    mkdirs: z.boolean().optional(),
  })
  .strict();

export const FsListStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("fs_list"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    path: ExprStringSchema.optional(),
    suffix: z.string().min(1).optional(),
    recursive: z.boolean().optional(),
  })
  .strict();

/** True when the path exists inside the capability root (M15). */
export const FsExistsStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("fs_exists"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    path: ExprStringSchema,
  })
  .strict();

/** Deletes a file, or a folder with `recursive: true`, inside the capability root (M15). */
export const FsDeleteStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("fs_delete"),
    when: ExprStringSchema.optional(),
    capability: NodeIdSchema,
    path: ExprStringSchema,
    recursive: z.boolean().optional(),
    not_found_error: z.string().regex(ERROR_CODE_REGEX).optional(),
  })
  .strict();

export const ReturnStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("return"),
    status: z.number().int().min(100).max(599).optional(),
    exit_code: z.union([z.number().int().min(0).max(255), ExprStringSchema]).optional(),
    value: ExprStringSchema.optional(),
    body: z.record(z.string().min(1), ExprStringSchema).optional(),
    raw_body: ExprStringSchema.optional(),
    body_base64: ExprStringSchema.optional(),
    content_type: z.string().min(1).optional(),
    headers: z.record(z.string().min(1), ExprStringSchema).optional(),
  })
  .strict();

export const LeafStepSchema = z.discriminatedUnion("op", [
  GuardStepSchema,
  DbGetStepSchema,
  DbQueryStepSchema,
  DbInsertStepSchema,
  DbUpdateStepSchema,
  DbDeleteStepSchema,
  LetStepSchema,
  MapStepSchema,
  ReduceStepSchema,
  SelectStepSchema,
  CallStepSchema,
  FsReadStepSchema,
  FsWriteStepSchema,
  FsListStepSchema,
  FsExistsStepSchema,
  FsDeleteStepSchema,
  HttpCallStepSchema,
  CustomCallStepSchema,
  ReturnStepSchema,
]);

export type LeafStep = z.infer<typeof LeafStepSchema>;

export const TransactionStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("transaction"),
    capability: NodeIdSchema,
    isolation: z.enum(["read_committed", "serializable"]).optional(),
    steps: z.array(LeafStepSchema).min(1),
  })
  .strict();

export const ParallelStepSchema = z
  .object({
    id: NodeIdSchema,
    op: z.literal("parallel"),
    max_concurrency: z.number().int().min(1).max(100),
    mode: z.enum(["fail_fast", "all_settled"]),
    branches: z.record(z.string().regex(/^[a-z][a-z0-9_]{0,48}$/), LeafStepSchema),
  })
  .strict();

export const TopLevelStepSchema = z.discriminatedUnion("op", [
  GuardStepSchema,
  DbGetStepSchema,
  DbQueryStepSchema,
  DbInsertStepSchema,
  DbUpdateStepSchema,
  DbDeleteStepSchema,
  LetStepSchema,
  MapStepSchema,
  ReduceStepSchema,
  SelectStepSchema,
  CallStepSchema,
  FsReadStepSchema,
  FsWriteStepSchema,
  FsListStepSchema,
  FsExistsStepSchema,
  FsDeleteStepSchema,
  HttpCallStepSchema,
  CustomCallStepSchema,
  TransactionStepSchema,
  ParallelStepSchema,
  ReturnStepSchema,
]);

export type TopLevelStep = z.infer<typeof TopLevelStepSchema>;

export const EndpointTestSchema = z
  .object({
    id: NodeIdSchema,
    seed: z
      .record(
        NodeIdSchema,
        z.array(
          z.record(
            z.string().min(1),
            z.union([
              z.string(),
              z.number(),
              z.boolean(),
              z.null(),
              z.record(z.string(), z.unknown()),
              z.array(z.unknown()),
            ]),
          ),
        ),
      )
      .optional(),
    request: z
      .object({
        method: z.enum(["GET", "POST", "PUT", "PATCH", "DELETE"]).optional(),
        path: z.string().min(1).optional(),
        headers: z.record(z.string().min(1), z.string()).optional(),
        params: z.record(z.string().min(1), z.string()).optional(),
        query: z.record(z.string().min(1), z.string()).optional(),
        body: z.record(z.string().min(1), z.unknown()).optional(),
        auth: z
          .object({
            sub: z.string().optional(),
            role: z.string().optional(),
          })
          .strict()
          .optional(),
      })
      .strict(),
    expect: z
      .object({
        status: z.number().int().min(100).max(599),
        headers: z.record(z.string().min(1), z.string()).optional(),
        body_match: z.record(z.string().min(1), z.unknown()).optional(),
        json_equals: z.unknown().optional(),
        text_equals: z.string().optional(),
        text_contains: z.string().optional(),
      })
      .strict(),
  })
  .strict();

export const EndpointFailureDlqSchema = z
  .object({
    capability: NodeIdSchema,
    table: NodeIdSchema,
    values: z.record(z.string().regex(COLUMN_NAME_REGEX), ExprStringSchema),
    status: z.number().int().min(200).max(599).optional(),
    body: z.record(z.string().min(1), ExprStringSchema).optional(),
  })
  .strict();

export const EndpointSchema = z
  .object({
    schema_version: z.literal(SCHEMA_VERSION),
    kind: z.literal("endpoint"),
    id: NodeIdSchema,
    uses: z.array(z.string().min(1)).optional(),
    route: z
      .object({
        method: z.enum(["GET", "POST", "PUT", "PATCH", "DELETE"]),
        path: z.string().regex(/^\/.*$/),
      })
      .strict(),
    auth: z
      .object({
        required: z.boolean(),
        roles: z.array(z.string().min(1)).optional(),
      })
      .strict()
      .optional(),
    idempotency: z
      .object({
        header: z.string().min(1),
        capability: NodeIdSchema,
        table: NodeIdSchema,
        ttl_seconds: z.number().int().positive(),
      })
      .strict()
      .optional(),
    retry: RetryPolicySchema.optional(),
    on_failure_dlq: EndpointFailureDlqSchema.optional(),
    input: z
      .object({
        params: ObjectSchema.optional(),
        query: ObjectSchema.optional(),
        headers: ObjectSchema.optional(),
        body: ObjectSchema.optional(),
      })
      .strict()
      .optional(),
    output: z.record(z.string().regex(/^[1-5][0-9]{2}$/), ObjectSchema),
    steps: z.array(TopLevelStepSchema).min(1),
    tests: z.array(EndpointTestSchema).optional(),
  })
  .strict();

export type EndpointDocument = z.infer<typeof EndpointSchema>;

export const JobSchema = z
  .object({
    schema_version: z.literal(SCHEMA_VERSION),
    kind: z.literal("job"),
    id: NodeIdSchema,
    uses: z.array(z.string().min(1)).optional(),
    trigger: z.enum(["cron", "queue", "cli_batch"]),
    schedule: z.string().min(1).optional(),
    source: z
      .object({
        type: z.enum(["csv_stream", "json_stream", "db_cursor"]),
        schema: ObjectSchema,
        path: z.union([EnvRefSchema, z.string().min(1)]).optional(),
        table: NodeIdSchema.optional(),
        batch_size: z.number().int().positive().optional(),
      })
      .strict(),
    concurrency: z.number().int().min(1).max(100),
    retry: RetryPolicySchema,
    dlq: z.union([
      z.object({ table: NodeIdSchema }).strict(),
      z.object({ file_path: z.string().min(1) }).strict(),
    ]),
    summary_table: z
      .object({
        table: NodeIdSchema,
        values: z.record(z.string().regex(COLUMN_NAME_REGEX), ExprStringSchema),
      })
      .strict()
      .optional(),
    steps: z.array(TopLevelStepSchema).min(1),
  })
  .strict();

export type JobDocument = z.infer<typeof JobSchema>;

export const SeedRowsSchema = z.record(
  NodeIdSchema,
  z.array(
    z.record(
      z.string().min(1),
      z.union([
        z.string(),
        z.number(),
        z.boolean(),
        z.null(),
        z.record(z.string(), z.unknown()),
        z.array(z.unknown()),
      ]),
    ),
  ),
);

export const FnTestSchema = z
  .object({
    id: NodeIdSchema,
    seed: SeedRowsSchema.optional(),
    args: z.record(z.string().min(1), z.unknown()),
    expect: z
      .object({
        returns_equals: z.unknown().optional(),
        returns_match: z.record(z.string().min(1), z.unknown()).optional(),
        error_code: z.string().regex(ERROR_CODE_REGEX).optional(),
      })
      .strict(),
  })
  .strict();

export const FnSchema = z
  .object({
    schema_version: z.literal(SCHEMA_VERSION),
    kind: z.literal("fn"),
    id: NodeIdSchema,
    uses: z.array(z.string().min(1)).optional(),
    description: z.string().min(1).optional(),
    /** `false`: only documents in the same namespace folder may call it (M15). Default `true`. */
    export: z.boolean().optional(),
    input: ObjectSchema,
    output: TypeRefSchema,
    steps: z.array(TopLevelStepSchema).min(1),
    tests: z.array(FnTestSchema).optional(),
  })
  .strict();

export type FnDocument = z.infer<typeof FnSchema>;

export const CommandTestSchema = z
  .object({
    id: NodeIdSchema,
    seed: SeedRowsSchema.optional(),
    args: z.record(z.string().min(1), z.unknown()).optional(),
    flags: z.record(z.string().min(1), z.unknown()).optional(),
    files: z.record(z.string().min(1), z.string()).optional(),
    expect: z
      .object({
        exit_code: z.number().int().min(0).max(255),
        stdout_equals: z.string().optional(),
        stdout_contains: z.string().optional(),
        json_equals: z.unknown().optional(),
        files_written: z.array(z.string().min(1)).optional(),
        error_code: z.string().regex(ERROR_CODE_REGEX).optional(),
      })
      .strict(),
  })
  .strict();

export const CommandSchema = z
  .object({
    schema_version: z.literal(SCHEMA_VERSION),
    kind: z.literal("command"),
    id: NodeIdSchema,
    uses: z.array(z.string().min(1)).optional(),
    cli: z
      .object({
        name: z.string().regex(/^[a-z][a-z0-9-]{0,48}$/),
        description: z.string().min(1).optional(),
      })
      .strict(),
    input: z
      .object({
        args: ObjectSchema.optional(),
        flags: ObjectSchema.optional(),
      })
      .strict()
      .optional(),
    output: TypeRefSchema.optional(),
    /** fs capability id -> flag name: the flag, when given, sets that capability's root (M15). */
    fs_roots: z.record(NodeIdSchema, z.string().min(1)).optional(),
    steps: z.array(TopLevelStepSchema).min(1),
    tests: z.array(CommandTestSchema).optional(),
  })
  .strict();

export type CommandDocument = z.infer<typeof CommandSchema>;

/**
 * A named type (M13): a record (`fields`) or a tagged sum type (`tag` + `variants`, each variant a
 * record; the tag field holds the variant name). Types may refer to other types by `ref`, but not
 * in a cycle (MMX-E013) — trees are node tables, not recursive types.
 */
export const TypeDocSchema = z
  .object({
    schema_version: z.literal(SCHEMA_VERSION),
    kind: z.literal("type"),
    id: NodeIdSchema,
    description: z.string().min(1).optional(),
    /** `false`: only documents in the same namespace folder may refer to it (M15). Default `true`. */
    export: z.boolean().optional(),
    fields: ObjectSchema.optional(),
    tag: z.string().regex(COLUMN_NAME_REGEX).optional(),
    variants: z.record(z.string().regex(/^[a-z][a-z0-9_]{0,48}$/), ObjectSchema).optional(),
  })
  .strict();

export type TypeDocument = z.infer<typeof TypeDocSchema>;

export const MmxDocumentSchema = z.discriminatedUnion("kind", [
  ModelSchema,
  EndpointSchema,
  JobSchema,
  FnSchema,
  CommandSchema,
  TypeDocSchema,
]);

export type MmxDocument = z.infer<typeof MmxDocumentSchema>;
