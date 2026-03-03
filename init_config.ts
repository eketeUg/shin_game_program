import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { Keypair, Connection } from "@solana/web3.js";
import { ShinWager } from "./target/types/shin_wager";
import fs from "fs";

async function main() {
    const connection = new Connection("https://api.devnet.solana.com", "confirmed");
    const walletWrapper = new anchor.Wallet(
        Keypair.fromSecretKey(
            Buffer.from(JSON.parse(fs.readFileSync("/Users/ekete/.config/solana/id.json", "utf-8")))
        )
    );
    const provider = new anchor.AnchorProvider(connection, walletWrapper, {
        preflightCommitment: "confirmed",
    });
    anchor.setProvider(provider);

    const program = anchor.workspace.ShinWager as Program<ShinWager>;

    console.log("Initializing Global Game Config PDA...");
    try {
        const tx = await program.methods
            .initializeConfig(200, 200) // 2% fee
            .rpc();
        console.log("Success! TX:", tx);
    } catch(err) {
        console.error("Config already exists or failed:", err);
    }
}

main().catch(console.error);
