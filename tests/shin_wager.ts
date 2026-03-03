import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { ShinWager } from "../target/types/shin_wager";
import { expect } from "chai";
import { Keypair, SystemProgram, LAMPORTS_PER_SOL } from "@solana/web3.js";

describe("shin_wager", () => {
  anchor.setProvider(anchor.AnchorProvider.env());

  const provider = anchor.getProvider() as anchor.AnchorProvider;
  const program = anchor.workspace.shinWager as Program<ShinWager>;

  const admin = Keypair.generate();
  const player1 = Keypair.generate();
  const player2 = Keypair.generate();
  const spectator1 = Keypair.generate();
  const spectator2 = Keypair.generate();
  const oracle = Keypair.generate();

  const matchId = new anchor.BN(1);
  const wagerAmount = new anchor.BN(1 * LAMPORTS_PER_SOL);
  const betAmountP1 = new anchor.BN(5 * LAMPORTS_PER_SOL);
  const betAmountP2 = new anchor.BN(2 * LAMPORTS_PER_SOL);

  let configPubkey: anchor.web3.PublicKey;
  let matchPubkey: anchor.web3.PublicKey;
  let betPubkey1: anchor.web3.PublicKey;
  let betPubkey2: anchor.web3.PublicKey;

  before(async () => {
    // Airdrop SOL
    const airdropSignatures = await Promise.all([
      provider.connection.requestAirdrop(admin.publicKey, 10 * LAMPORTS_PER_SOL),
      provider.connection.requestAirdrop(player1.publicKey, 10 * LAMPORTS_PER_SOL),
      provider.connection.requestAirdrop(player2.publicKey, 10 * LAMPORTS_PER_SOL),
      provider.connection.requestAirdrop(spectator1.publicKey, 10 * LAMPORTS_PER_SOL),
      provider.connection.requestAirdrop(spectator2.publicKey, 10 * LAMPORTS_PER_SOL),
      provider.connection.requestAirdrop(oracle.publicKey, 10 * LAMPORTS_PER_SOL),
    ]);

    for (let sig of airdropSignatures) {
      await provider.connection.confirmTransaction(sig);
    }

    // Derive PDAs
    [configPubkey] = anchor.web3.PublicKey.findProgramAddressSync(
      [Buffer.from("config")],
      program.programId
    );

    [matchPubkey] = anchor.web3.PublicKey.findProgramAddressSync(
      [Buffer.from("match"), matchId.toArrayLike(Buffer, "le", 8)],
      program.programId
    );

    [betPubkey1] = anchor.web3.PublicKey.findProgramAddressSync(
      [Buffer.from("bet"), matchId.toArrayLike(Buffer, "le", 8), spectator1.publicKey.toBuffer()],
      program.programId
    );

    [betPubkey2] = anchor.web3.PublicKey.findProgramAddressSync(
      [Buffer.from("bet"), matchId.toArrayLike(Buffer, "le", 8), spectator2.publicKey.toBuffer()],
      program.programId
    );
  });

  it("Initializes Config", async () => {
    await program.methods
      .initializeConfig(200, 200) // 2% wager fee, 2% bet fee
      .accounts({
        admin: admin.publicKey,
      })
      .signers([admin])
      .rpc();

    const config = await program.account.config.fetch(configPubkey);
    expect(config.admin.toBase58()).to.equal(admin.publicKey.toBase58());
    expect(config.wagerFeeBps).to.equal(200);
    expect(config.betFeeBps).to.equal(200);
    expect(config.collectedFees.toNumber()).to.equal(0);
  });

  it("Initializes a Match", async () => {
    await program.methods
      .initializeMatch(matchId, wagerAmount)
      .accounts({
        player1: player1.publicKey,
      })
      .signers([player1])
      .rpc();

    const match = await program.account.match.fetch(matchPubkey);
    expect(match.player1.toBase58()).to.equal(player1.publicKey.toBase58());
    expect(match.player2).to.be.null;
    expect(match.wagerAmount.toNumber()).to.equal(wagerAmount.toNumber());
    expect(match.state).to.deep.equal({ waiting: {} });
  });

  it("Player 2 Joins the Match", async () => {
    await program.methods
      .joinMatch(matchId)
      .accounts({
        player2: player2.publicKey,
      })
      .signers([player2])
      .rpc();

    const match = await program.account.match.fetch(matchPubkey);
    expect(match.player2?.toBase58()).to.equal(player2.publicKey.toBase58());
    expect(match.state).to.deep.equal({ inProgress: {} });
  });

  it("Spectator 1 Places a Bet on Player 1", async () => {
    await program.methods
      .placeBet(matchId, player1.publicKey, betAmountP1)
      .accounts({
        spectator: spectator1.publicKey,
      })
      .signers([spectator1])
      .rpc();

    const bet = await program.account.bet.fetch(betPubkey1);
    expect(bet.spectator.toBase58()).to.equal(spectator1.publicKey.toBase58());
    expect(bet.predictedWinner.toBase58()).to.equal(player1.publicKey.toBase58());
    expect(bet.amount.toNumber()).to.equal(betAmountP1.toNumber());

    const match = await program.account.match.fetch(matchPubkey);
    expect(match.totalBetsP1.toNumber()).to.equal(betAmountP1.toNumber());
  });

  it("Spectator 2 Places a Bet on Player 2", async () => {
    await program.methods
      .placeBet(matchId, player2.publicKey, betAmountP2)
      .accounts({
        spectator: spectator2.publicKey,
      })
      .signers([spectator2])
      .rpc();

    const bet = await program.account.bet.fetch(betPubkey2);
    expect(bet.spectator.toBase58()).to.equal(spectator2.publicKey.toBase58());
    expect(bet.amount.toNumber()).to.equal(betAmountP2.toNumber());

    const match = await program.account.match.fetch(matchPubkey);
    expect(match.totalBetsP2.toNumber()).to.equal(betAmountP2.toNumber());
  });

  it("Oracle Resolves the Match with Player 1 as Winner", async () => {
    const p1BalanceBefore = await provider.connection.getBalance(player1.publicKey);
    const totalWagerPool = wagerAmount.toNumber() * 2;
    const wagerFee = Math.floor((totalWagerPool * 200) / 10000);
    const expectedPayout = totalWagerPool - wagerFee;

    await program.methods
      .resolveMatch(matchId, player1.publicKey)
      .accounts({
        oracle: oracle.publicKey,
        winnerAccount: player1.publicKey,
      })
      .signers([oracle])
      .rpc();

    const match = await program.account.match.fetch(matchPubkey);
    expect(match.state).to.deep.equal({ resolved: {} });
    expect(match.winner?.toBase58()).to.equal(player1.publicKey.toBase58());

    const config = await program.account.config.fetch(configPubkey);
    expect(config.collectedFees.toNumber()).to.equal(wagerFee);

    const p1BalanceAfter = await provider.connection.getBalance(player1.publicKey);
    expect(p1BalanceAfter - p1BalanceBefore).to.equal(expectedPayout);
  });

  it("Admin Claims Collected Fees", async () => {
    const configBefore = await program.account.config.fetch(configPubkey);
    const amountToClaim = configBefore.collectedFees.toNumber();
    expect(amountToClaim).to.be.greaterThan(0);

    const adminBalanceBefore = await provider.connection.getBalance(admin.publicKey);

    const sig = await program.methods
      .claimFees()
      .accounts({
        admin: admin.publicKey,
      })
      .signers([admin])
      .rpc();

    const tx = await provider.connection.getTransaction(sig, { commitment: 'confirmed' });
    const fee = tx?.meta?.fee || 0;

    const adminBalanceAfter = await provider.connection.getBalance(admin.publicKey);
    const configAfter = await program.account.config.fetch(configPubkey);

    expect(configAfter.collectedFees.toNumber()).to.equal(0);
    expect(adminBalanceAfter - adminBalanceBefore + fee).to.equal(amountToClaim);
  });
});
