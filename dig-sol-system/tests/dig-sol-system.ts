import * as anchor from "@anchor-lang/core";
import { Program } from "@anchor-lang/core";
import { DigSolSystem } from "../target/types/dig_sol_system";

describe("dig-sol-system", () => {
  // Configure the client to use the local cluster.
  anchor.setProvider(anchor.AnchorProvider.env());

  const program = anchor.workspace.digSolSystem as Program<DigSolSystem>;

  it("Is initialized!", async () => {
    // Add your test here.
    const tx = await program.methods.initialize().rpc();
    console.log("Your transaction signature", tx);
  });
});
