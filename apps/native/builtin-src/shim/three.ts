// Подмена three при сборке встроенных модулей v2: hero-модулям нужны только векторы для значений uniform.

export class Vector2 {
  constructor(public x = 0, public y = 0) {}
  set(x: number, y: number): this {
    this.x = x;
    this.y = y;
    return this;
  }
}

export class Vector3 {
  constructor(public x = 0, public y = 0, public z = 0) {}
  set(x: number, y: number, z: number): this {
    this.x = x;
    this.y = y;
    this.z = z;
    return this;
  }
}

export class Vector4 {
  constructor(public x = 0, public y = 0, public z = 0, public w = 0) {}
  set(x: number, y: number, z: number, w: number): this {
    this.x = x;
    this.y = y;
    this.z = z;
    this.w = w;
    return this;
  }
}
