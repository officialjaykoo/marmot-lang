export class A2DomainError extends Error {
  readonly code: string;
  readonly httpStatus: number;

  constructor(code: string, httpStatus: number, message: string) {
    super(message);
    this.name = "A2DomainError";
    this.code = code;
    this.httpStatus = httpStatus;
  }
}

export class A2UpstreamError extends Error {
  readonly code = "UPSTREAM_ERROR";
  readonly httpStatus = 502;

  constructor(message: string) {
    super(message);
    this.name = "A2UpstreamError";
  }
}
