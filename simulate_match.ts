import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { Keypair, Connection, SystemProgram, PublicKey } from "@solana/web3.js";
import { ShinWager } from "./target/types/shin_wager";
import fs from "fs";

async function main() {
    const connection = new Connection("https://api.devnet.solana.com", "confirmed");
    const payer = Keypair.fromSecretKey(
        Buffer.from(JSON.parse(fs.readFileSync("/Users/ekete/.config/solana/id.json", "utf-8")))
    );
    const walletWrapper = new anchor.Wallet(payer);
    const provider = new anchor.AnchorProvider(connection, walletWrapper, {
        preflightCommitment: "confirmed",
    });
    anchor.setProvider(provider);

    const program = anchor.workspace.ShinWager as Program<ShinWager>;

    const matchIdSeed = new anchor.BN(Math.floor(Math.random() * 1000000000));
    const wagerAmount = new anchor.BN(0.1 * 1000000000);

    const [matchPda] = PublicKey.findProgramAddressSync(
        [Buffer.from("match"), matchIdSeed.toArrayLike(Buffer, "le", 8)],
        program.programId
    );

    const [configPda] = PublicKey.findProgramAddressSync(
        [Buffer.from("config")],
        program.programId
    );

    console.log("Simulating Match Initialization...");
    try {
        const tx = await program.methods
            .initializeMatch(matchIdSeed, wagerAmount)
            .accounts({
                player1: payer.publicKey,
            })
            .signers([payer])
            .simulate();
            
        console.log("Simulation Result:", tx);
    } catch(err) {
        console.error("Simulation failed:", err);
    }
}

main().catch(console.error);
