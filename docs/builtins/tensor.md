# tensor (moved to the official package `tensor`)

`tensor.*` and `Tensor<[R, C]>` (matrices whose sizes the checker knows, E220) are no longer in the core. They are in the official package `tensor`: its document `docs/tensor.md` has everything this page had. Add it with `marmot add https://github.com/officialjaykoo/marmot-tensor@v0.1.0 --as tensor` (see [packages](../rules/10-packages.md)); without it the checker says E305 with this line.
